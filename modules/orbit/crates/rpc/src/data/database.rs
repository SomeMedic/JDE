//! One connection per user query. Only explicitly specified TCP targets and
//! inline credentials are used. URL options cannot select a socket or PEM file.
use super::Table;
use crate::{error, text};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::TryStreamExt;
use percent_encoding::percent_decode_str;
use serde_json::{Value, json};
use sqlx::{
    AssertSqlSafe, Column, ColumnIndex, ConnectOptions, Database, Decode, Either, Executor, MySql,
    Postgres, Row, SqlSafeStr, Statement, TypeInfo,
    mysql::{MySqlConnectOptions, MySqlSslMode},
    postgres::{PgConnectOptions, PgSslMode},
};
use url::Url;

const POSTGRES_SCHEMA: &str = "SELECT table_schema, table_name, column_name, data_type
    FROM information_schema.columns WHERE table_schema NOT IN ('pg_catalog', 'information_schema')
    ORDER BY table_schema, table_name, ordinal_position";
const MYSQL_SCHEMA: &str = "SELECT table_schema, table_name, column_name, data_type
    FROM information_schema.columns WHERE table_schema = DATABASE()
    ORDER BY table_name, ordinal_position";

fn decoded(value: &str) -> Result<String, String> {
    let field = percent_decode_str(value)
        .decode_utf8()
        .map_err(|_| "Invalid UTF-8 in connection URL")?;
    if field.contains('\0') {
        return Err("Invalid connection URL".into());
    }
    Ok(field.into_owned())
}

fn use_tls(url: &Url) -> Result<bool, String> {
    let mut mode = None;
    for (name, value) in url.query_pairs() {
        if mode.is_some() || !matches!(name.as_ref(), "sslmode" | "ssl-mode") {
            return Err("Only one sslmode or ssl-mode parameter is supported".into());
        }
        mode = Some(match value.to_lowercase().as_str() {
            "disable" | "disabled" => false,
            "require" | "required" | "verify-full" | "verify_identity" | "verify-identity" => true,
            _ => return Err("Use sslmode=verify-full or sslmode=disable".into()),
        });
    }
    Ok(mode.unwrap_or(true))
}

fn read_statement(sql: &str) -> bool {
    let first = sql
        .split(|c: char| !c.is_ascii_alphabetic())
        .next()
        .unwrap_or_default();
    matches!(
        first.to_ascii_uppercase().as_str(),
        "SELECT" | "WITH" | "SHOW" | "VALUES" | "TABLE"
    ) && !sql
        .split(|c: char| !c.is_ascii_alphabetic())
        .any(|word| word.eq_ignore_ascii_case("outfile") || word.eq_ignore_ascii_case("dumpfile"))
}

pub(super) async fn query(
    url: &Url,
    options: &Value,
    sql: &str,
    limit: usize,
    discover: bool,
    emit: &mut dyn FnMut(Value),
) -> Result<Table, String> {
    let mysql = url.scheme() == "mysql";
    let sql = match (discover, mysql) {
        (true, true) => MYSQL_SCHEMA,
        (true, false) => POSTGRES_SCHEMA,
        (false, _) => sql,
    };
    let read_only = discover || options["readOnly"] != false;
    if read_only && !read_statement(sql) {
        return Err(
            "Read-only is enabled. Start the query with SELECT, WITH, SHOW, TABLE or VALUES."
                .into(),
        );
    }
    let host = url
        .host_str()
        .ok_or("Missing database host")?
        .trim_matches(['[', ']']);
    let database = decoded(url.path().trim_start_matches('/'))?;
    let mut user = decoded(url.username())?;
    if let Some(name) = options["username"].as_str().filter(|s| !s.is_empty()) {
        user = name.to_owned();
    }
    let password = match options["password"].as_str().filter(|s| !s.is_empty()) {
        Some(p) => p.to_owned(),
        None => decoded(url.password().unwrap_or_default())?,
    };
    if host.contains('%')
        || database.is_empty()
        || database.contains('/')
        || user.is_empty()
        || user.contains('\0')
        || password.contains('\0')
        || url.fragment().is_some()
    {
        return Err("Specify a database host, username and database".into());
    }
    let tls = use_tls(url)?;
    let ca = text(&options["caCert"]);
    if !tls && !ca.is_empty() {
        return Err("Enable database TLS to use a CA certificate".into());
    }
    let connection_error =
        |_: sqlx::Error| "Database connection failed. Check host, TLS and credentials.".to_owned();
    if mysql {
        let mut settings = MySqlConnectOptions::new()
            .host(host)
            .port(url.port().unwrap_or(3306))
            .database(&database)
            .username(&user)
            .password(&password)
            .ssl_mode(if tls {
                MySqlSslMode::VerifyIdentity
            } else {
                MySqlSslMode::Disabled
            });
        if !ca.is_empty() {
            settings = settings.ssl_ca_from_pem(ca.as_bytes().to_vec());
        }
        let mut conn = settings
            .disable_statement_logging()
            .connect()
            .await
            .map_err(connection_error)?;
        emit(json!({"kind":"connected", "body":"MySQL"}));
        execute::<MySql>(&mut conn, sql, limit, read_only, |result| {
            result.rows_affected()
        })
        .await
    } else {
        let mut settings = PgConnectOptions::new_without_pgpass()
            .host(host)
            .port(url.port().unwrap_or(5432))
            .database(&database)
            .username(&user)
            .password(&password)
            .ssl_mode(if tls {
                PgSslMode::VerifyFull
            } else {
                PgSslMode::Disable
            });
        if !ca.is_empty() {
            settings = settings.ssl_root_cert_from_pem(ca.as_bytes().to_vec());
        }
        let mut conn = settings
            .disable_statement_logging()
            .connect()
            .await
            .map_err(connection_error)?;
        emit(json!({"kind":"connected", "body":"PostgreSQL"}));
        execute::<Postgres>(&mut conn, sql, limit, read_only, |result| {
            result.rows_affected()
        })
        .await
    }
}

async fn execute<DB: Database>(
    conn: &mut DB::Connection,
    sql: &str,
    limit: usize,
    read_only: bool,
    affected: impl Fn(DB::QueryResult) -> u64,
) -> Result<Table, String>
where
    for<'a> &'a mut DB::Connection: Executor<'a, Database = DB>,
    usize: ColumnIndex<DB::Row>,
    for<'a> Option<&'a str>: Decode<'a, DB>,
    for<'a> Vec<u8>: Decode<'a, DB>,
{
    if read_only {
        sqlx::raw_sql("START TRANSACTION READ ONLY")
            .execute(&mut *conn)
            .await
            .map_err(error)?;
    }
    // The entire SQL statement comes from the SQL editor, with no interpolation
    // of source names, credentials or other data by this client. Both drivers'
    // prepare protocols accept just one statement. Use the same SQL in text
    // mode to preserve arbitrary column types, dates, and decimal precision.
    let sql = AssertSqlSafe(sql).into_sql_str();
    let statement = conn.prepare(sql.clone()).await.map_err(error)?;
    let columns = statement
        .columns()
        .iter()
        .map(|c| c.name().to_owned())
        .collect();
    let mut result = Table::new(columns, limit)?;
    let mut stream = sqlx::raw_sql(sql).fetch_many(&mut *conn);
    while let Some(step) = stream.try_next().await.map_err(error)? {
        match step {
            Either::Left(done) => result.affected = affected(done),
            Either::Right(row) => {
                if row.len() != result.columns.len() {
                    return Err("Unexpected result columns".into());
                }
                let added = result.push(|i| {
                    let value = match row.try_get_unchecked::<Option<&str>, _>(i) {
                        Ok(None) => Value::Null,
                        Ok(Some(s)) => match row.columns()[i].type_info().name() {
                            "BOOL" => json!(s == "t" || s == "1"),
                            "INT2" | "INT4" | "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" => s
                                .parse::<i64>()
                                .map(Value::from)
                                .unwrap_or_else(|_| json!(s)),
                            _ => json!(s),
                        },
                        Err(_) => {
                            let bytes: Vec<u8> = row.try_get_unchecked(i).map_err(error)?;
                            json!(STANDARD.encode(bytes))
                        }
                    };
                    Ok(value)
                })?;
                // For a write with RETURNING, drain the stream to see the
                // actual completion status even when the preview is full.
                if !added && read_only {
                    break;
                }
            }
        }
    }
    // This connection is never pooled. Closing it also discards read-only
    // transaction state on cancellation, truncation or a decoding error.
    Ok(result)
}
