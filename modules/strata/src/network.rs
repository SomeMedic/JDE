//! Persistent PostgreSQL and MySQL/MariaDB connections, owned by Strata's worker.
//!
//! Values use the prepared protocol, never SQL substitution. A result preview is
//! bounded, while completion packets are drained to preserve transaction state.
//! Cancellation or a deadline drops the physical connection: a partially read
//! protocol stream must never be reused or silently replayed.
use crate::{
    driver::{
        Column as ResultColumn, Driver, MAX_COLUMNS, MAX_SQL, QueryResult, binary_parameter,
        validate_query,
    },
    model::ConnectionConfig,
    temporal,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use bigdecimal::BigDecimal;
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlparser::{
    ast::{
        CreateTableOptions, Expr, FromTable, ObjectName, Query, SetExpr, SqlOption,
        Statement as SqlStatement, TableFactor, TableObject, TableWithJoins, Visit, Visitor,
    },
    dialect::{Dialect, MySqlDialect, PostgreSqlDialect},
    parser::Parser,
    tokenizer::{Token, Tokenizer, Whitespace},
};
use sqlx::{
    AssertSqlSafe, Column, ConnectOptions, Either, Encode, Executor, Postgres, Row, SqlSafeStr,
    Statement, Type, TypeInfo, ValueRef,
    encode::IsNull,
    error::BoxDynError,
    mysql::{MySqlConnectOptions, MySqlConnection, MySqlRow, MySqlSslMode},
    postgres::{PgArgumentBuffer, PgConnectOptions, PgConnection, PgRow, PgSslMode, PgTypeInfo},
};
use std::{
    future::Future,
    ops::ControlFlow,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use time::{
    Date, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset,
    format_description::well_known::Rfc3339, macros::format_description,
};
use tokio::runtime::Runtime;
use uuid::Uuid;

enum Connection {
    Postgres(PgConnection),
    MySql(MySqlConnection),
}

struct Network {
    runtime: Runtime,
    connection: Option<Connection>,
    timeout: Duration,
    read_only: bool,
    mysql: bool,
    mysql_transaction: bool,
    // Must outlive the socket using it, and is dropped after that socket.
    _tunnel: Option<crate::ssh::Tunnel>,
}

impl Drop for Network {
    fn drop(&mut self) {
        let _context = self.runtime.enter();
        self.connection.take();
    }
}

/// A checked server-inferred binary parameter for text, enums and non-finite
/// SQL values unsupported by time/BigDecimal. The original expected OID is
/// retained; ordinary `String` would instead tell PostgreSQL this is TEXT.
struct PgEncoded {
    value: Option<Vec<u8>>,
    info: PgTypeInfo,
}

impl Type<Postgres> for PgEncoded {
    fn type_info() -> PgTypeInfo {
        <String as Type<Postgres>>::type_info()
    }
    fn compatible(_: &PgTypeInfo) -> bool {
        true
    }
}

impl Encode<'_, Postgres> for PgEncoded {
    fn encode_by_ref(&self, buffer: &mut PgArgumentBuffer) -> Result<IsNull, BoxDynError> {
        match &self.value {
            Some(value) => {
                buffer.extend_from_slice(value);
                Ok(IsNull::No)
            }
            None => Ok(IsNull::Yes),
        }
    }
    fn produces(&self) -> Option<PgTypeInfo> {
        Some(self.info.clone())
    }
    fn size_hint(&self) -> usize {
        self.value.as_ref().map_or(0, Vec::len)
    }
}

fn database_error(error: sqlx::Error) -> String {
    match error {
        sqlx::Error::Database(database) => {
            let code = database
                .code()
                .map(|value| value.into_owned())
                .unwrap_or_default();
            if code.len() <= 16 && code.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
                format!("database_error:{code}")
            } else {
                "database_error".into()
            }
        }
        sqlx::Error::ColumnDecode { .. } | sqlx::Error::Decode(_) => {
            "unsupported_column_type".into()
        }
        sqlx::Error::Io(_) | sqlx::Error::Tls(_) | sqlx::Error::Protocol(_) => {
            "connection_lost".into()
        }
        _ => "database_request_failed".into(),
    }
}

fn bounded<T>(
    runtime: &Runtime,
    timeout: Duration,
    cancel: &AtomicBool,
    future: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    if cancel.load(Ordering::Acquire) {
        return Err("query_cancelled".into());
    }
    runtime.block_on(async {
        tokio::pin!(future);
        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);
        loop {
            tokio::select! {
                biased;
                _ = &mut deadline => return Err("query_timeout".into()),
                _ = tokio::time::sleep(Duration::from_millis(10)) => {
                    if cancel.load(Ordering::Acquire) {
                        return Err("query_cancelled".into());
                    }
                }
                result = &mut future => return result,
            }
        }
    })
}

fn tls_consistent(config: &ConnectionConfig) -> Result<(), String> {
    if config.tls.mode == "disable"
        && (!config.tls.ca_pem.is_empty()
            || !config.tls.certificate_pem.is_empty()
            || !config.tls.private_key_pem.is_empty())
    {
        return Err("tls_required_for_certificates".into());
    }
    if config.tls.certificate_pem.is_empty() != config.tls.private_key_pem.is_empty() {
        return Err("tls_client_identity_incomplete".into());
    }
    Ok(())
}

fn pg_options(config: &ConnectionConfig) -> Result<PgConnectOptions, String> {
    tls_consistent(config)?;
    // SQLx's constructor reads these implicit libpq settings and has no API to
    // clear them. The module process normally starts with an empty environment;
    // refuse implicit routing/certificate/startup overrides in direct callers.
    for variable in [
        "PGHOSTADDR",
        "PGSSLROOTCERT",
        "PGSSLCERT",
        "PGSSLKEY",
        "PGOPTIONS",
    ] {
        if std::env::var_os(variable).is_some_and(|value| !value.is_empty()) {
            return Err("postgres_environment_override_not_allowed".into());
        }
    }
    let mut options = PgConnectOptions::new_without_pgpass()
        .host(&config.host)
        .port(if config.port == 0 { 5432 } else { config.port })
        .database(&config.database)
        .username(&config.username)
        .password(&config.password)
        .application_name("JDE Strata")
        // SQLx cannot issue a public CancelRequest after a dropped query. A
        // server-side ceiling also bounds work if the peer disconnects mid-run.
        // Leave a small margin so the client's deadline owns normal reporting.
        .options([(
            "statement_timeout",
            (config.timeout_seconds * 1000 + 250).to_string(),
        )])
        .statement_cache_capacity(0)
        .ssl_mode(if config.tls.mode == "disable" {
            PgSslMode::Disable
        } else {
            PgSslMode::VerifyFull
        });
    if !config.tls.ca_pem.is_empty() {
        options = options.ssl_root_cert_from_pem(config.tls.ca_pem.as_bytes().to_vec());
    }
    if !config.tls.certificate_pem.is_empty() {
        options = options
            .ssl_client_cert_from_pem(config.tls.certificate_pem.as_bytes())
            .ssl_client_key_from_pem(config.tls.private_key_pem.as_bytes());
    }
    Ok(options.disable_statement_logging())
}

fn mysql_options(config: &ConnectionConfig) -> Result<MySqlConnectOptions, String> {
    tls_consistent(config)?;
    let mut options = MySqlConnectOptions::new()
        .host(&config.host)
        .tls_sni_servername(&config.host)
        .port(if config.port == 0 { 3306 } else { config.port })
        .database(&config.database)
        .username(&config.username)
        .password(&config.password)
        .statement_cache_capacity(0)
        .ssl_mode(if config.tls.mode == "disable" {
            MySqlSslMode::Disabled
        } else {
            MySqlSslMode::VerifyIdentity
        });
    if !config.tls.ca_pem.is_empty() {
        options = options.ssl_ca_from_pem(config.tls.ca_pem.as_bytes().to_vec());
    }
    if !config.tls.certificate_pem.is_empty() {
        options = options
            .ssl_client_cert_from_pem(config.tls.certificate_pem.as_bytes())
            .ssl_client_key_from_pem(config.tls.private_key_pem.as_bytes());
    }
    Ok(options.disable_statement_logging())
}

pub fn open(config: &ConnectionConfig, cancel: &AtomicBool) -> Result<Box<dyn Driver>, String> {
    config.validate()?;
    let mysql = matches!(config.engine.as_str(), "mysql" | "mariadb");
    let tunnel = if config.ssh.is_some() {
        let mut target = config.clone();
        if target.port == 0 {
            target.port = if mysql { 3306 } else { 5432 };
        }
        Some(crate::ssh::Tunnel::open(&target, cancel)?)
    } else {
        None
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "database_runtime_failed")?;
    let timeout = Duration::from_secs(config.timeout_seconds);
    let connection = match config.engine.as_str() {
        "postgres" => {
            let mut options = pg_options(config)?;
            if let Some(tunnel) = &tunnel {
                let (_, port) = tunnel.endpoint();
                // host() remains the configured database hostname for SNI and
                // certificate validation; only the network endpoint changes.
                options = options.hostaddr(std::net::Ipv4Addr::LOCALHOST).port(port);
            }
            Connection::Postgres(bounded(&runtime, timeout, cancel, async {
                let mut connection = options
                    .connect()
                    .await
                    .map_err(|_| "database_connection_failed")?;
                if config.read_only {
                    sqlx::raw_sql("SET default_transaction_read_only = on")
                        .execute(&mut connection)
                        .await
                        .map_err(database_error)?;
                }
                Ok(connection)
            })?)
        }
        "mysql" | "mariadb" => {
            let mut options = mysql_options(config)?;
            if let Some(tunnel) = &tunnel {
                let (host, port) = tunnel.endpoint();
                options = options.host(&host).port(port);
            }
            Connection::MySql(bounded(&runtime, timeout, cancel, async {
                let mut connection = options
                    .connect()
                    .await
                    .map_err(|_| "database_connection_failed")?;
                // MariaDB and MySQL use different names and units for their
                // session statement limit. Only these fixed, validated options
                // are generated here; no arbitrary server options are accepted.
                let version: String = sqlx::query_scalar("SELECT VERSION()")
                    .fetch_one(&mut connection)
                    .await
                    .map_err(database_error)?;
                let timeout_sql = if version.to_ascii_lowercase().contains("mariadb") {
                    format!(
                        "SET SESSION max_statement_time = {}.250",
                        config.timeout_seconds
                    )
                } else {
                    format!(
                        "SET SESSION max_execution_time = {}",
                        config.timeout_seconds * 1000 + 250
                    )
                };
                sqlx::raw_sql(AssertSqlSafe(timeout_sql.as_str()).into_sql_str())
                    .execute(&mut connection)
                    .await
                    .map_err(|_| "server_statement_timeout_unavailable")?;
                if config.read_only {
                    sqlx::raw_sql("SET SESSION TRANSACTION READ ONLY")
                        .execute(&mut connection)
                        .await
                        .map_err(database_error)?;
                }
                Ok(connection)
            })?)
        }
        _ => return Err("unsupported_engine".into()),
    };
    Ok(Box::new(Network {
        runtime,
        connection: Some(connection),
        timeout,
        read_only: config.read_only,
        mysql,
        mysql_transaction: false,
        _tunnel: tunnel,
    }))
}

impl Driver for Network {
    fn is_connected(&self) -> bool {
        self.connection.is_some()
    }

    fn query(
        &mut self,
        sql: &str,
        params: &[Value],
        limit: usize,
        cancel: &AtomicBool,
    ) -> Result<QueryResult, String> {
        validate_query(sql, params, limit, cancel)?;
        if self.read_only && !control(sql, params) {
            read_only_sql(sql, self.mysql)?;
        }
        let plan = if self.mysql && !self.read_only {
            Some(mysql_plan(sql, params)?)
        } else {
            None
        };
        let connection = self.connection.as_mut().ok_or("connection_lost")?;
        let result = match connection {
            Connection::Postgres(connection) => bounded(
                &self.runtime,
                self.timeout,
                cancel,
                pg_query(connection, sql, params, limit, self.read_only),
            ),
            Connection::MySql(connection) => bounded(&self.runtime, self.timeout, cancel, async {
                if let Some(plan) = &plan {
                    mysql_guard(connection, plan, self.mysql_transaction).await?;
                }
                let result = mysql_query(connection, sql, params, limit, self.read_only).await?;
                if matches!(plan, Some(MySqlPlan::Begin)) {
                    mysql_marker(connection, false).await?;
                }
                Ok(result)
            }),
        };
        if result.is_ok() {
            match plan {
                Some(MySqlPlan::Begin) => self.mysql_transaction = true,
                Some(MySqlPlan::End) => self.mysql_transaction = false,
                _ => {}
            }
        }
        if result.as_ref().is_err_and(|error| {
            matches!(
                error.as_str(),
                "query_cancelled"
                    | "query_timeout"
                    | "connection_lost"
                    | "transaction_state_lost"
                    | "rollback_incomplete_non_transactional"
                    | "transaction_completion_warning"
            )
        }) {
            // Drop within the runtime because SQLx's cleanup may need its IO context.
            let _context = self.runtime.enter();
            self.connection.take();
            self.mysql_transaction = false;
        }
        result
    }

    fn administration(&mut self, sql: &str, cancel: &AtomicBool) -> Result<QueryResult, String> {
        if !self.mysql || self.read_only {
            return self.query(sql, &[], 100, cancel);
        }
        validate_query(sql, &[], 100, cancel)?;
        if self.mysql_transaction {
            return Err("finish_open_transaction_first".into());
        }
        // This is an internal path for Session's already reviewed statement.
        // Session owns the CREATE/ALTER/DROP/... gate and confirmation; duplicating
        // only part of that contract here would silently remove admin features.
        // Still require exactly one parsed statement and an idle connection.
        mysql_administration_sql(sql)?;
        let Some(Connection::MySql(connection)) = self.connection.as_mut() else {
            return Err("connection_lost".into());
        };
        let result = bounded(
            &self.runtime,
            self.timeout,
            cancel,
            mysql_query(connection, sql, &[], 100, false),
        );
        if result.as_ref().is_err_and(|error| {
            matches!(
                error.as_str(),
                "query_cancelled" | "query_timeout" | "connection_lost"
            )
        }) {
            let _context = self.runtime.enter();
            self.connection.take();
        }
        result
    }
}

fn parameter_text(value: &Value) -> Result<Option<String>, String> {
    match value {
        Value::Null => Ok(None),
        Value::String(value) => Ok(Some(value.clone())),
        Value::Bool(_) | Value::Number(_) => Ok(Some(value.to_string())),
        _ => Err("invalid_parameter".into()),
    }
}

fn parse_parameter<T: std::str::FromStr>(value: &Value) -> Result<Option<T>, String> {
    parameter_text(value)?
        .map(|value| value.parse().map_err(|_| "parameter_type_mismatch".into()))
        .transpose()
}

fn temporal_parameter<T>(
    value: &Value,
    parse: impl FnOnce(&str) -> Option<T>,
) -> Result<Option<T>, String> {
    parameter_text(value)?
        .map(|value| parse(&value).ok_or_else(|| "parameter_type_mismatch".to_owned()))
        .transpose()
}

fn parse_date(s: &str) -> Option<Date> {
    Date::parse(s, format_description!("[year]-[month]-[day]")).ok()
}

fn parse_time(s: &str) -> Option<Time> {
    Time::parse(
        s,
        format_description!("[hour]:[minute][optional [:[second][optional [.[subsecond]]]]]"),
    )
    .ok()
}

fn parse_timestamp(s: &str) -> Option<PrimitiveDateTime> {
    let (date, time) = s.split_once([' ', 'T'])?;
    Some(parse_date(date)?.with_time(parse_time(time)?))
}

fn parse_timestamptz(s: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(s, &Rfc3339)
        .ok()?
        .checked_to_offset(UtcOffset::UTC)
}

// Bind according to the server's Parse metadata. In particular NULL and decimal
// text must not be sent as TEXT when a NUMERIC/UUID/timestamp parameter is expected.
fn bind_pg<'q>(
    mut query: sqlx::query::Query<'q, Postgres, sqlx::postgres::PgArguments>,
    values: &[Value],
    types: &[PgTypeInfo],
) -> Result<sqlx::query::Query<'q, Postgres, sqlx::postgres::PgArguments>, String> {
    if values.len() != types.len() {
        return Err("parameter_count_mismatch".into());
    }
    for (value, info) in values.iter().zip(types) {
        if let Some(bytes) = pg_special_parameter(info.name(), value) {
            query = query.bind(PgEncoded {
                value: Some(bytes),
                info: info.clone(),
            });
            continue;
        }
        query = match info.name() {
            "BOOL" => query.bind(parse_parameter::<bool>(value)?),
            "INT2" => query.bind(parse_parameter::<i16>(value)?),
            "INT4" => query.bind(parse_parameter::<i32>(value)?),
            "INT8" => query.bind(parse_parameter::<i64>(value)?),
            "FLOAT4" => query.bind(parse_parameter::<f32>(value)?),
            "FLOAT8" => query.bind(parse_parameter::<f64>(value)?),
            "NUMERIC" => query.bind(parse_parameter::<BigDecimal>(value)?),
            "UUID" => query.bind(parse_parameter::<Uuid>(value)?),
            "JSON" | "JSONB" => query.bind(parse_parameter::<Value>(value)?),
            "DATE" => query.bind(temporal_parameter(value, parse_date)?),
            "TIME" => query.bind(temporal_parameter(value, parse_time)?),
            "TIMESTAMP" => query.bind(temporal_parameter(value, parse_timestamp)?),
            "TIMESTAMPTZ" => query.bind(temporal_parameter(value, parse_timestamptz)?),
            "BYTEA" => {
                let bytes = if value.is_object() {
                    binary_parameter(value)?
                } else {
                    parameter_text(value)?
                        .map(|text| {
                            STANDARD
                                .decode(text)
                                .map_err(|_| "parameter_type_mismatch".to_owned())
                        })
                        .transpose()?
                };
                query.bind(bytes)
            }
            "TEXT" | "VARCHAR" | "BPCHAR" | "CHAR" | "NAME" | "UNKNOWN" => query.bind(PgEncoded {
                value: parameter_text(value)?.map(String::into_bytes),
                info: info.clone(),
            }),
            _ if matches!(info.kind(), sqlx::postgres::PgTypeKind::Enum(_)) => {
                query.bind(PgEncoded {
                    value: parameter_text(value)?.map(String::into_bytes),
                    info: info.clone(),
                })
            }
            _ => return Err("unsupported_parameter_type".into()),
        };
    }
    Ok(query)
}

fn pg_special_parameter(kind: &str, value: &Value) -> Option<Vec<u8>> {
    if !matches!(kind, "NUMERIC" | "DATE" | "TIMESTAMP" | "TIMESTAMPTZ") {
        return None;
    }
    let text = value.as_str()?.to_ascii_lowercase();
    match (kind, text.as_str()) {
        ("NUMERIC", "nan") => Some(vec![0, 0, 0, 0, 0xc0, 0, 0, 0]),
        ("NUMERIC", "infinity" | "+infinity") => Some(vec![0, 0, 0, 0, 0xd0, 0, 0, 0]),
        ("NUMERIC", "-infinity") => Some(vec![0, 0, 0, 0, 0xf0, 0, 0, 0]),
        ("DATE", "infinity" | "+infinity") => Some(i32::MAX.to_be_bytes().to_vec()),
        ("DATE", "-infinity") => Some(i32::MIN.to_be_bytes().to_vec()),
        ("TIMESTAMP" | "TIMESTAMPTZ", "infinity" | "+infinity") => {
            Some(i64::MAX.to_be_bytes().to_vec())
        }
        ("TIMESTAMP" | "TIMESTAMPTZ", "-infinity") => Some(i64::MIN.to_be_bytes().to_vec()),
        _ => None,
    }
}

fn pg_value(row: &PgRow, index: usize) -> Result<Value, String> {
    let raw = row.try_get_raw(index).map_err(database_error)?;
    if raw.is_null() {
        return Ok(Value::Null);
    }
    let info = row.columns()[index].type_info();
    // time/BigDecimal intentionally exclude PostgreSQL's non-finite sentinels.
    // Preserve those SQL values as text rather than turning a whole grid into a
    // decoding failure or a misleading null.
    if let Some(value) = pg_non_finite(
        info.name(),
        raw.as_bytes().map_err(|_| "unsupported_column_type")?,
    ) {
        return Ok(json!(value));
    }
    Ok(match info.name() {
        "BOOL" => json!(row.try_get::<bool, _>(index).map_err(database_error)?),
        "INT2" => json!(row.try_get::<i16, _>(index).map_err(database_error)?),
        "INT4" => json!(row.try_get::<i32, _>(index).map_err(database_error)?),
        // JSON/JavaScript numbers cannot represent all BIGINT identifiers.
        "INT8" => json!(
            row.try_get::<i64, _>(index)
                .map_err(database_error)?
                .to_string()
        ),
        "FLOAT4" => float_value(f64::from(
            row.try_get::<f32, _>(index).map_err(database_error)?,
        )),
        "FLOAT8" => float_value(row.try_get::<f64, _>(index).map_err(database_error)?),
        "NUMERIC" => {
            let decimal = row
                .try_get::<BigDecimal, _>(index)
                .map_err(database_error)?;
            // SQLx decodes base-10000 digits and can retain padding beyond the
            // server's display scale. The wire dscale preserves NUMERIC(…,s)
            // formatting without converting through an imprecise float.
            let bytes = raw.as_bytes().map_err(|_| "unsupported_column_type")?;
            if bytes.len() < 8 {
                return Err("unsupported_column_type".into());
            }
            let scale = i64::from(u16::from_be_bytes([bytes[6], bytes[7]]));
            json!(decimal.with_scale(scale).to_string())
        }
        "UUID" => json!(
            row.try_get::<Uuid, _>(index)
                .map_err(database_error)?
                .to_string()
        ),
        "JSON" | "JSONB" => json!({"json":row.try_get::<Value, _>(index).map_err(database_error)?}),
        "DATE" => json!(
            row.try_get::<Date, _>(index)
                .map_err(database_error)?
                .to_string()
        ),
        "TIME" => Value::String(temporal::clock(row.try_get(index).map_err(database_error)?)),
        "TIMESTAMP" => Value::String(temporal::timestamp(
            row.try_get(index).map_err(database_error)?,
        )),
        "TIMESTAMPTZ" => {
            // SQLx decodes the wire instant at UTC. Keep the same explicit
            // offset and fraction precision as the grid's prepared input.
            let t: OffsetDateTime = row.try_get(index).map_err(database_error)?;
            Value::String(format!("{}T{}+00:00", t.date(), temporal::clock(t.time())))
        }
        "BYTEA" => binary_value(
            row.try_get::<Vec<u8>, _>(index).map_err(database_error)?,
            "base64",
        ),
        "TEXT" | "VARCHAR" | "BPCHAR" | "CHAR" | "NAME" | "UNKNOWN" => json!(
            row.try_get_unchecked::<String, _>(index)
                .map_err(database_error)?
        ),
        _ if matches!(info.kind(), sqlx::postgres::PgTypeKind::Enum(_)) => json!(
            row.try_get_unchecked::<String, _>(index)
                .map_err(database_error)?
        ),
        _ => binary_value(
            raw.as_bytes()
                .map_err(|_| "unsupported_column_type")?
                .to_vec(),
            "postgres-binary",
        ),
    })
}

fn float_value(value: f64) -> Value {
    if value.is_finite() {
        json!(value)
    } else {
        json!(value.to_string())
    }
}

fn pg_non_finite(kind: &str, bytes: &[u8]) -> Option<&'static str> {
    match (kind, bytes) {
        ("DATE", [0x7f, 0xff, 0xff, 0xff])
        | ("TIMESTAMP" | "TIMESTAMPTZ", [0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]) => {
            Some("infinity")
        }
        ("DATE", [0x80, 0, 0, 0]) | ("TIMESTAMP" | "TIMESTAMPTZ", [0x80, 0, 0, 0, 0, 0, 0, 0]) => {
            Some("-infinity")
        }
        ("NUMERIC", [_, _, _, _, 0xc0, 0, _, _]) => Some("NaN"),
        ("NUMERIC", [_, _, _, _, 0xd0, 0, _, _]) => Some("Infinity"),
        ("NUMERIC", [_, _, _, _, 0xf0, 0, _, _]) => Some("-Infinity"),
        _ => None,
    }
}

fn binary_value(bytes: Vec<u8>, encoding: &str) -> Value {
    if encoding == "base64" {
        json!({"base64":STANDARD.encode(bytes)})
    } else {
        // An unknown PostgreSQL native binary value is not a BYTEA parameter.
        json!({"encoding":encoding,"data":STANDARD.encode(bytes)})
    }
}

fn mysql_value(row: &MySqlRow, index: usize) -> Result<Value, String> {
    let raw = row.try_get_raw(index).map_err(database_error)?;
    let info = row.columns()[index].type_info();
    if matches!(info.name(), "DATE" | "DATETIME" | "TIMESTAMP") {
        // SQLx's generic is_null intentionally treats MySQL zero dates as SQL
        // NULL. A database editor must preserve their distinct stored values.
        return match row.try_get_unchecked::<Vec<u8>, _>(index) {
            Ok(bytes) => mysql_temporal(&bytes, info.name() == "DATE").map(Value::String),
            Err(_) if raw.is_null() => Ok(Value::Null),
            Err(error) => Err(database_error(error)),
        };
    }
    if raw.is_null() {
        return Ok(Value::Null);
    }
    Ok(match info.name() {
        "BOOLEAN" => json!(row.try_get::<bool, _>(index).map_err(database_error)?),
        "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" => {
            json!(row.try_get::<i32, _>(index).map_err(database_error)?)
        }
        "TINYINT UNSIGNED" | "SMALLINT UNSIGNED" | "MEDIUMINT UNSIGNED" | "INT UNSIGNED" => {
            json!(row.try_get::<u32, _>(index).map_err(database_error)?)
        }
        "BIGINT" => json!(
            row.try_get::<i64, _>(index)
                .map_err(database_error)?
                .to_string()
        ),
        "BIGINT UNSIGNED" => json!(
            row.try_get::<u64, _>(index)
                .map_err(database_error)?
                .to_string()
        ),
        "FLOAT" => float_value(f64::from(
            row.try_get::<f32, _>(index).map_err(database_error)?,
        )),
        "DOUBLE" => float_value(row.try_get::<f64, _>(index).map_err(database_error)?),
        "DECIMAL" => json!(
            row.try_get::<BigDecimal, _>(index)
                .map_err(database_error)?
                .to_string()
        ),
        "JSON" => json!({"json":row.try_get::<Value, _>(index).map_err(database_error)?}),
        "TIME" => json!(
            row.try_get::<sqlx::mysql::types::MySqlTime, _>(index)
                .map_err(database_error)?
                .to_string()
        ),
        "BINARY" | "VARBINARY" | "TINYBLOB" | "BLOB" | "MEDIUMBLOB" | "LONGBLOB" | "BIT" => {
            binary_value(
                row.try_get::<Vec<u8>, _>(index).map_err(database_error)?,
                "base64",
            )
        }
        _ => match row.try_get::<String, _>(index) {
            Ok(value) => json!(value),
            Err(_) => binary_value(
                row.try_get_unchecked::<Vec<u8>, _>(index)
                    .map_err(database_error)?,
                "base64",
            ),
        },
    })
}

fn mysql_temporal(bytes: &[u8], date_only: bool) -> Result<String, String> {
    let zero = if date_only {
        "0000-00-00"
    } else {
        "0000-00-00 00:00:00"
    };
    if bytes == [0] {
        return Ok(zero.into());
    }
    if !matches!(bytes.first(), Some(4 | 7 | 11)) || bytes.len() != usize::from(bytes[0]) + 1 {
        return Err("unsupported_column_type".into());
    }
    let year = u16::from_le_bytes([bytes[1], bytes[2]]);
    if year > 9999 || bytes[3] > 12 || bytes[4] > 31 {
        return Err("unsupported_column_type".into());
    }
    let mut value = format!("{year:04}-{:02}-{:02}", bytes[3], bytes[4]);
    if !date_only {
        let (hour, minute, second) = if bytes[0] >= 7 {
            (bytes[5], bytes[6], bytes[7])
        } else {
            (0, 0, 0)
        };
        if hour > 23 || minute > 59 || second > 59 {
            return Err("unsupported_column_type".into());
        }
        value.push_str(&format!(" {hour:02}:{minute:02}:{second:02}"));
        if bytes[0] == 11 {
            let fraction = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
            if fraction > 999999 {
                return Err("unsupported_column_type".into());
            }
            value.push_str(&format!(".{fraction:06}"));
        }
    }
    Ok(value)
}

fn control(sql: &str, params: &[Value]) -> bool {
    params.is_empty()
        && matches!(
            sql.trim()
                .trim_end_matches(';')
                .trim()
                .to_ascii_uppercase()
                .as_str(),
            "BEGIN" | "BEGIN TRANSACTION" | "START TRANSACTION" | "COMMIT" | "ROLLBACK"
        )
}

fn read_only_query(query: &Query) -> bool {
    if !query.locks.is_empty()
        || query.with.as_ref().is_some_and(|with| {
            with.cte_tables
                .iter()
                .any(|cte| !read_only_query(&cte.query))
        })
    {
        return false;
    }
    fn body(expression: &SetExpr) -> bool {
        match expression {
            SetExpr::Select(select) => select.into.is_none(),
            SetExpr::Query(query) => read_only_query(query),
            SetExpr::SetOperation { left, right, .. } => body(left) && body(right),
            SetExpr::Values(_) | SetExpr::Table(_) => true,
            _ => false,
        }
    }
    body(&query.body)
}

/// A grammar gate complements actual server read-only transactions. In MySQL,
/// DDL and procedures can perform implicit commits; allowing those solely on
/// the strength of START TRANSACTION READ ONLY would be unsafe.
#[derive(Debug)]
struct MySqlCommentDialect;

// Used only for tokenization, never parsing. sqlparser's MySQL tokenizer expands
// /*!...*/ before returning tokens; retain comments so the guard can reject
// executable comments independently of server version. Preserve MySQL lexical
// rules and identity, including quoted strings, backslashes, # and -- comments.
impl Dialect for MySqlCommentDialect {
    fn dialect(&self) -> std::any::TypeId {
        MySqlDialect {}.dialect()
    }
    fn is_identifier_start(&self, ch: char) -> bool {
        MySqlDialect {}.is_identifier_start(ch)
    }
    fn is_identifier_part(&self, ch: char) -> bool {
        MySqlDialect {}.is_identifier_part(ch)
    }
    fn is_delimited_identifier_start(&self, ch: char) -> bool {
        MySqlDialect {}.is_delimited_identifier_start(ch)
    }
    fn supports_string_literal_backslash_escape(&self) -> bool {
        MySqlDialect {}.supports_string_literal_backslash_escape()
    }
    fn ignores_wildcard_escapes(&self) -> bool {
        MySqlDialect {}.ignores_wildcard_escapes()
    }
    fn supports_numeric_prefix(&self) -> bool {
        MySqlDialect {}.supports_numeric_prefix()
    }
    fn requires_single_line_comment_whitespace(&self) -> bool {
        MySqlDialect {}.requires_single_line_comment_whitespace()
    }
    fn supports_multiline_comment_hints(&self) -> bool {
        false
    }
}

fn parsed_sql(sql: &str, mysql: bool, error: &str) -> Result<SqlStatement, String> {
    // Session's confirmed MariaDB actual-plan wrapper is not understood by
    // sqlparser's table-statistics ANALYZE grammar. Parse its exact equivalent
    // as EXPLAIN ANALYZE so the original statement keeps the same safety gate.
    const MARIA_ANALYZE: &str = "ANALYZE FORMAT=JSON ";
    let trimmed = sql.trim_start();
    let normalized = (mysql
        && trimmed
            .get(..MARIA_ANALYZE.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(MARIA_ANALYZE)))
    .then(|| format!("EXPLAIN ANALYZE {}", &trimmed[MARIA_ANALYZE.len()..]));
    let sql = normalized.as_deref().unwrap_or(sql);
    let mysql_dialect = MySqlDialect {};
    let pg_dialect = PostgreSqlDialect {};
    let dialect: &dyn Dialect = if mysql { &mysql_dialect } else { &pg_dialect };
    let mysql_lexer = MySqlCommentDialect;
    let lexer: &dyn Dialect = if mysql { &mysql_lexer } else { dialect };
    let tokens = Tokenizer::new(lexer, sql).tokenize().map_err(|_| error)?;
    // MySQL/MariaDB execute versioned comments that ordinary SQL parsers treat
    // as whitespace. Reject those actual comment tokens, while quoted strings
    // containing the same characters remain ordinary, safe data.
    if mysql
        && tokens.iter().any(|token| {
            matches!(token,
        Token::Whitespace(Whitespace::MultiLineComment(comment))
        if comment.starts_with('!') || comment.starts_with("M!") || comment.starts_with("m!"))
        })
    {
        return Err(error.into());
    }
    let mut statements = Parser::new(dialect)
        .with_tokens(tokens)
        .parse_statements()
        .map_err(|_| error)?;
    if statements.len() != 1 {
        return Err(error.into());
    }
    Ok(statements.remove(0))
}

fn read_only_sql(sql: &str, mysql: bool) -> Result<(), String> {
    let statement = parsed_sql(sql, mysql, "read_only_statement_required")?;
    fn allowed(statement: &SqlStatement) -> bool {
        match statement {
            SqlStatement::Query(query) => read_only_query(query),
            SqlStatement::Explain { statement, .. } => allowed(statement),
            _ => false,
        }
    }
    if allowed(&statement) {
        Ok(())
    } else {
        Err("read_only_statement_required".into())
    }
}

/// Validate exactly one MySQL/MariaDB administrative statement after Session's
/// command-category gate. Failure is always `administration_statement_required`.
pub(crate) fn mysql_administration_sql(sql: &str) -> Result<(), String> {
    match parsed_sql(sql, true, "administration_statement_required") {
        Ok(_) => Ok(()),
        // sqlparser 0.62 does not implement MySQL's ALTER TABLE ... ENGINE.
        // Keep this reviewed-only server operation available with a complete,
        // narrow token grammar; never use this fallback in mysql_plan.
        Err(_) if mysql_engine_change(sql) => Ok(()),
        Err(error) => Err(error),
    }
}

fn mysql_engine_change(sql: &str) -> bool {
    let Ok(mut tokens) = Tokenizer::new(&MySqlCommentDialect, sql).tokenize() else {
        return false;
    };
    if tokens.iter().any(|token| {
        matches!(token, Token::Whitespace(Whitespace::MultiLineComment(comment))
            if comment.starts_with('!') || comment.starts_with("M!") || comment.starts_with("m!"))
    }) {
        return false;
    }
    tokens.retain(|token| !matches!(token, Token::Whitespace(_)));
    if matches!(tokens.last(), Some(Token::SemiColon)) {
        tokens.pop();
    }
    let word = |token: &Token, expected: &str| matches!(token, Token::Word(word) if word.quote_style.is_none() && word.value.eq_ignore_ascii_case(expected));
    let [alter, table, rest @ ..] = tokens.as_slice() else {
        return false;
    };
    if !word(alter, "ALTER") || !word(table, "TABLE") {
        return false;
    }
    let rest = match rest {
        [Token::Word(_), Token::Period, Token::Word(_), rest @ ..] => rest,
        [Token::Word(_), rest @ ..] => rest,
        _ => return false,
    };
    let [engine, rest @ ..] = rest else {
        return false;
    };
    if !word(engine, "ENGINE") {
        return false;
    }
    let rest = rest.strip_prefix(&[Token::Eq]).unwrap_or(rest);
    matches!(rest, [Token::Word(value)] if value.quote_style.is_none()
        && !value.value.is_empty()
        && value.value.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'))
}

#[derive(Debug, PartialEq, Eq)]
enum MySqlPlan {
    Read,
    Write {
        schema: Option<String>,
        table: String,
    },
    Begin,
    End,
}

fn mysql_target(name: &ObjectName) -> Result<MySqlPlan, String> {
    let parts = name
        .0
        .iter()
        .map(|part| {
            part.as_ident()
                .map(|ident| ident.value.clone())
                .filter(|value| {
                    !value.is_empty() && value.chars().count() <= 64 && !value.contains('\0')
                })
                .ok_or("transaction_safety_unknown")
        })
        .collect::<Result<Vec<_>, _>>()?;
    let (schema, table) = match parts.as_slice() {
        [table] => (None, table.clone()),
        [schema, table] => (Some(schema.clone()), table.clone()),
        _ => return Err("transaction_safety_unknown".into()),
    };
    Ok(MySqlPlan::Write { schema, table })
}

fn mysql_table(table: &TableWithJoins) -> Result<MySqlPlan, String> {
    if let TableFactor::Table {
        name, args: None, ..
    } = &table.relation
        && table.joins.is_empty()
    {
        mysql_target(name)
    } else {
        Err("transaction_safety_unknown".into())
    }
}

fn mysql_plan(sql: &str, params: &[Value]) -> Result<MySqlPlan, String> {
    if control(sql, params) {
        return Ok(
            if sql.trim_start().to_ascii_uppercase().starts_with("BEGIN")
                || sql.trim_start().to_ascii_uppercase().starts_with("START")
            {
                MySqlPlan::Begin
            } else {
                MySqlPlan::End
            },
        );
    }
    let statement = parsed_sql(sql, true, "transaction_safety_unknown")?;
    // Visit every nested query, including subqueries in expressions. SELECT
    // INTO OUTFILE/DUMPFILE is an irreversible filesystem write, not a read.
    struct NoExport;
    impl Visitor for NoExport {
        type Break = ();
        fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<Self::Break> {
            fn safe(body: &SetExpr) -> bool {
                match body {
                    SetExpr::Select(select) => select.into.is_none(),
                    SetExpr::Query(_) | SetExpr::Values(_) | SetExpr::Table(_) => true,
                    SetExpr::SetOperation { left, right, .. } => safe(left) && safe(right),
                    _ => false,
                }
            }
            if safe(&query.body) {
                ControlFlow::Continue(())
            } else {
                ControlFlow::Break(())
            }
        }
    }
    if statement.visit(&mut NoExport).is_break() {
        return Err("transaction_safety_unknown".into());
    }
    fn classify(statement: &SqlStatement) -> Result<MySqlPlan, String> {
        match statement {
            SqlStatement::Query(_)
            | SqlStatement::ShowVariable { .. }
            | SqlStatement::ShowVariables { .. }
            | SqlStatement::ShowStatus { .. }
            | SqlStatement::ShowCreate { .. }
            | SqlStatement::ShowColumns { .. }
            | SqlStatement::ShowDatabases { .. }
            | SqlStatement::ShowTables { .. }
            | SqlStatement::ShowViews { .. }
            | SqlStatement::ShowSchemas { .. }
            | SqlStatement::ShowProcessList { .. }
            | SqlStatement::ShowCollation { .. }
            | SqlStatement::ShowCharset(_) => Ok(MySqlPlan::Read),
            SqlStatement::Explain {
                analyze, statement, ..
            } => {
                let plan = classify(statement)?;
                if *analyze {
                    Ok(plan)
                } else if matches!(plan, MySqlPlan::Read | MySqlPlan::Write { .. }) {
                    // Estimated plans never execute the underlying mutation and
                    // Session intentionally leaves their transaction idle.
                    Ok(MySqlPlan::Read)
                } else {
                    Err("transaction_safety_unknown".into())
                }
            }
            SqlStatement::Insert(insert) => match &insert.table {
                TableObject::TableName(name) => mysql_target(name),
                _ => Err("transaction_safety_unknown".into()),
            },
            SqlStatement::Update(update) if update.from.is_none() => mysql_table(&update.table),
            SqlStatement::Delete(delete) if delete.tables.is_empty() && delete.using.is_none() => {
                let (FromTable::WithFromKeyword(from) | FromTable::WithoutKeyword(from)) =
                    &delete.from;
                match from.as_slice() {
                    [table] => mysql_table(table),
                    _ => Err("transaction_safety_unknown".into()),
                }
            }
            SqlStatement::CreateTable(_)
            | SqlStatement::CreateView(_)
            | SqlStatement::CreateIndex(_)
            | SqlStatement::AlterTable(_)
            | SqlStatement::AlterView { .. }
            | SqlStatement::Drop { .. }
            | SqlStatement::Truncate(_) => {
                Err("mysql_implicit_commit_requires_administrative_workflow".into())
            }
            _ => Err("transaction_safety_unknown".into()),
        }
    }
    classify(&statement)
}

/// A private savepoint detects server-side loss of the transaction without
/// privileged information_schema access or MariaDB-only session variables.
/// User SQL cannot replace it: transaction controls and opaque procedures are
/// excluded from the ordinary query path.
async fn mysql_marker(connection: &mut MySqlConnection, release: bool) -> Result<(), String> {
    if release {
        sqlx::raw_sql("RELEASE SAVEPOINT jde_strata_transaction")
            .execute(&mut *connection)
            .await
            .map_err(|_| "transaction_state_lost")?;
    } else {
        sqlx::raw_sql("SAVEPOINT jde_strata_transaction")
            .execute(&mut *connection)
            .await
            .map_err(|_| "transaction_state_lost")?;
    }
    Ok(())
}

async fn mysql_guard(
    connection: &mut MySqlConnection,
    plan: &MySqlPlan,
    transaction: bool,
) -> Result<(), String> {
    match plan {
        MySqlPlan::Begin if transaction => return Err("finish_open_transaction_first".into()),
        MySqlPlan::End | MySqlPlan::Write { .. } if !transaction => {
            return Err("explicit_transaction_required".into());
        }
        MySqlPlan::End | MySqlPlan::Write { .. } => {
            mysql_marker(connection, true).await?;
            if !matches!(plan, MySqlPlan::End) {
                mysql_marker(connection, false).await?;
            }
        }
        _ => {}
    }
    let MySqlPlan::Write { schema, table } = plan else {
        return Ok(());
    };
    let quoted = |value: &str| format!("`{}`", value.replace('`', "``"));
    let target = match schema {
        Some(schema) => format!("{}.{}", quoted(schema), quoted(table)),
        None => quoted(table),
    };
    // Hold a metadata lock through COMMIT/ROLLBACK before inspecting ENGINE, so
    // another session cannot race the check with ALTER TABLE ... ENGINE=MyISAM.
    let lock = format!("SELECT 1 FROM {target} LIMIT 0");
    sqlx::raw_sql(AssertSqlSafe(lock.as_str()).into_sql_str())
        .execute(&mut *connection)
        .await
        .map_err(database_error)?;
    // SHOW CREATE resolves the actual object used by this connection, including
    // a temporary table shadowing a persistent InnoDB table. information_schema
    // alone would incorrectly trust the persistent table's engine in that case.
    let show = format!("SHOW CREATE TABLE {target}");
    let row = sqlx::query(AssertSqlSafe(show.as_str()).into_sql_str())
        .fetch_one(&mut *connection)
        .await
        .map_err(database_error)?;
    let ddl: String = row.try_get(1).map_err(|_| "transaction_safety_unknown")?;
    if ddl.len() > MAX_SQL {
        return Err("transaction_safety_unknown".into());
    }
    let SqlStatement::CreateTable(create) = parsed_sql(&ddl, true, "transaction_safety_unknown")?
    else {
        return Err("transaction_safety_unknown".into());
    };
    let CreateTableOptions::Plain(options) = &create.table_options else {
        return Err("transaction_safety_unknown".into());
    };
    let engine = options
        .iter()
        .find_map(|option| match option {
            SqlOption::NamedParenthesizedList(value)
                if value.key.value.eq_ignore_ascii_case("ENGINE") && value.values.is_empty() =>
            {
                value.name.as_ref().map(|name| name.value.as_str())
            }
            SqlOption::KeyValue {
                key,
                value: Expr::Identifier(value),
            } if key.value.eq_ignore_ascii_case("ENGINE") => Some(value.value.as_str()),
            _ => None,
        })
        .ok_or("transaction_safety_unknown")?;
    let capability: Option<String> =
        sqlx::query_scalar("SELECT TRANSACTIONS FROM information_schema.ENGINES WHERE ENGINE = ?")
            .bind(engine)
            .fetch_optional(&mut *connection)
            .await
            .map_err(database_error)?;
    match capability.as_deref() {
        Some("YES") => {}
        Some("NO") => return Err("non_transactional_table_read_only".into()),
        _ => return Err("transaction_safety_unknown".into()),
    }
    if !create.temporary {
        let triggers: String = sqlx::query_scalar(
            "SELECT CAST(COUNT(*) AS CHAR) FROM information_schema.TRIGGERS WHERE EVENT_OBJECT_SCHEMA = COALESCE(?, DATABASE()) AND EVENT_OBJECT_TABLE = ?",
        )
        .bind(schema.as_deref())
        .bind(table)
        .fetch_one(&mut *connection)
        .await
        .map_err(database_error)?;
        if triggers != "0" {
            return Err("transaction_safety_unknown".into());
        }
    }
    Ok(())
}

async fn mysql_completion_warnings(connection: &mut MySqlConnection) -> Result<(), String> {
    // Text protocol avoids preparing a statement between ROLLBACK and reading
    // its diagnostic area; COM_STMT_PREPARE may replace server diagnostics.
    let mut warnings = sqlx::raw_sql("SHOW WARNINGS").fetch(&mut *connection);
    let mut warning = false;
    while let Some(row) = warnings.try_next().await.map_err(database_error)? {
        let code: u32 = row
            // SHOW WARNINGS uses signedness flags differently across servers,
            // but its text-protocol Code is always a nonnegative error number.
            .try_get_unchecked(1)
            .map_err(|_| "transaction_completion_warning")?;
        if code == 1196 {
            return Err("rollback_incomplete_non_transactional".into());
        }
        warning = true;
    }
    if warning {
        Err("transaction_completion_warning".into())
    } else {
        Ok(())
    }
}

async fn pg_query(
    connection: &mut PgConnection,
    sql: &str,
    params: &[Value],
    limit: usize,
    read_only: bool,
) -> Result<QueryResult, String> {
    if read_only && control(sql, params) {
        return Ok(QueryResult::default());
    }
    if read_only {
        sqlx::raw_sql("ROLLBACK; START TRANSACTION READ ONLY; SELECT 1")
            .execute(&mut *connection)
            .await
            .map_err(database_error)?;
    }
    let result = async {
        let sql = AssertSqlSafe(sql).into_sql_str();
        let statement = connection.prepare(sql).await.map_err(database_error)?;
        if statement.columns().len() > MAX_COLUMNS {
            return Err("column_limit_exceeded".into());
        }
        let columns = statement
            .columns()
            .iter()
            .map(|column| ResultColumn {
                name: column.name().to_owned(),
                data_type: column.type_info().name().to_owned(),
            })
            .collect();
        let parameter_types = match statement.parameters() {
            Some(Either::Left(types)) => types,
            _ if params.is_empty() => &[],
            _ => return Err("parameter_type_unavailable".into()),
        };
        let query = bind_pg(statement.query(), params, parameter_types)?;
        let mut stream = (&mut *connection).fetch_many(query);
        let mut result = QueryResult {
            columns,
            ..Default::default()
        };
        let mut steps = 0usize;
        while let Some(step) = stream.try_next().await.map_err(database_error)? {
            steps += 1;
            if steps.is_multiple_of(128) {
                tokio::task::yield_now().await;
            }
            match step {
                Either::Left(done) => result.affected = done.rows_affected(),
                Either::Right(row) => {
                    if result.truncated {
                        continue;
                    }
                    let values = (0..row.len())
                        .map(|index| pg_value(&row, index))
                        .collect::<Result<Vec<_>, _>>()?;
                    result.push(values, limit)?;
                }
            }
        }
        Ok(result)
    }
    .await;
    if read_only {
        let cleanup = sqlx::raw_sql("ROLLBACK")
            .execute(&mut *connection)
            .await
            .map_err(database_error);
        if cleanup.is_err() {
            return Err("connection_lost".into());
        }
    }
    result
}

async fn mysql_query(
    connection: &mut MySqlConnection,
    sql: &str,
    params: &[Value],
    limit: usize,
    read_only: bool,
) -> Result<QueryResult, String> {
    if read_only && control(sql, params) {
        return Ok(QueryResult::default());
    }
    if control(sql, params) {
        // Keep completion and its diagnostic area adjacent. Prepared execution
        // would enqueue COM_STMT_CLOSE before SHOW WARNINGS on cache-free
        // connections, potentially replacing the rollback diagnostics.
        let command = sql.trim_start().to_ascii_uppercase();
        let command = if command.starts_with("COMMIT") {
            "COMMIT"
        } else if command.starts_with("ROLLBACK") {
            "ROLLBACK"
        } else {
            "START TRANSACTION"
        };
        let done = sqlx::raw_sql(command)
            .execute(&mut *connection)
            .await
            .map_err(database_error)?;
        if matches!(command, "COMMIT" | "ROLLBACK") {
            mysql_completion_warnings(connection).await?;
        }
        return Ok(QueryResult {
            affected: done.rows_affected(),
            ..Default::default()
        });
    }
    if read_only {
        sqlx::raw_sql("ROLLBACK")
            .execute(&mut *connection)
            .await
            .map_err(database_error)?;
        sqlx::raw_sql("START TRANSACTION READ ONLY")
            .execute(&mut *connection)
            .await
            .map_err(database_error)?;
    }
    let result = async {
        let sql = AssertSqlSafe(sql).into_sql_str();
        let statement = connection.prepare(sql).await.map_err(database_error)?;
        if statement.columns().len() > MAX_COLUMNS {
            return Err("column_limit_exceeded".into());
        }
        let count = match statement.parameters() {
            Some(Either::Right(count)) => count,
            Some(Either::Left(types)) => types.len(),
            None => 0,
        };
        if count != params.len() {
            return Err("parameter_count_mismatch".into());
        }
        let columns = statement
            .columns()
            .iter()
            .map(|column| ResultColumn {
                name: column.name().to_owned(),
                data_type: column.type_info().name().to_owned(),
            })
            .collect();
        let mut query = statement.query();
        for value in params {
            query = match value {
                Value::Null => query.bind(Option::<String>::None),
                Value::Bool(value) => query.bind(*value),
                Value::Number(value) if value.is_i64() => query.bind(value.as_i64()),
                Value::Number(value) if value.is_u64() => query.bind(value.as_u64()),
                Value::Number(value) => query.bind(value.as_f64()),
                Value::String(value) => query.bind(value.clone()),
                Value::Object(_) => query.bind(binary_parameter(value)?),
                _ => return Err("invalid_parameter".into()),
            };
        }
        let mut stream = (&mut *connection).fetch_many(query);
        let mut result = QueryResult {
            columns,
            ..Default::default()
        };
        let mut steps = 0usize;
        while let Some(step) = stream.try_next().await.map_err(database_error)? {
            steps += 1;
            if steps.is_multiple_of(128) {
                tokio::task::yield_now().await;
            }
            match step {
                Either::Left(done) => result.affected = done.rows_affected(),
                Either::Right(row) => {
                    if result.truncated {
                        continue;
                    }
                    let values = (0..row.len())
                        .map(|index| mysql_value(&row, index))
                        .collect::<Result<Vec<_>, _>>()?;
                    result.push(values, limit)?;
                }
            }
        }
        Ok(result)
    }
    .await;
    if read_only {
        let cleanup = sqlx::raw_sql("ROLLBACK")
            .execute(&mut *connection)
            .await
            .map_err(database_error);
        if cleanup.is_err() {
            return Err("connection_lost".into());
        }
    }
    result
}

#[cfg(test)]
mod tests;
