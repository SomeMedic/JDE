//! Dedicated SQL Server and Oracle sessions; optional clients stay outside JDE core.
use crate::{
    driver::{
        Column, Driver, MAX_BYTES, MAX_COLUMNS, QueryResult, binary_parameter, validate_query,
    },
    model::ConnectionConfig,
    ssh::Tunnel,
    temporal,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlparser::{
    ast::{Query as AstQuery, SetExpr, Statement},
    dialect::{GenericDialect, MsSqlDialect},
    parser::Parser,
    tokenizer::{Token, Tokenizer},
};
use std::{
    future::Future,
    io::Read,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tiberius::{
    AuthMethod, Client, ColumnData, Config, EncryptionLevel, FromSql, Query, QueryItem,
};
use tokio::{net::TcpStream, runtime::Runtime};
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};

type TdsClient = Client<Compat<TcpStream>>;

pub fn open(config: &ConnectionConfig, cancel: &AtomicBool) -> Result<Box<dyn Driver>, String> {
    config.validate()?;
    if cancel.load(Ordering::Acquire) {
        return Err("cancelled".into());
    }
    match config.engine.as_str() {
        "sqlserver" => Ok(Box::new(SqlServer::open(config, cancel)?)),
        "oracle" => Ok(Box::new(Oracle::open(config, cancel)?)),
        _ => Err("unsupported_enterprise_engine".into()),
    }
}

fn runtime() -> Result<Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "database_runtime_failed".into())
}

async fn bounded<T>(
    duration: Duration,
    cancel: &AtomicBool,
    future: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    tokio::pin!(future);
    let deadline = tokio::time::sleep(duration);
    tokio::pin!(deadline);
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err("cancelled".into());
        }
        tokio::select! {
            value = &mut future => return value,
            _ = &mut deadline => return Err("query_timeout".into()),
            _ = tokio::time::sleep(Duration::from_millis(10)) => {}
        }
    }
}

// SQL Server's ApplicationIntent is routing metadata, not write protection.
// A parsed, single SELECT tree is mandatory; closed token exclusions additionally
// cover side-effecting SELECT forms and linked-server/external providers.
fn readonly_sqlserver(sql: &str) -> Result<(), String> {
    let dialect = MsSqlDialect {};
    let statements =
        Parser::parse_sql(&dialect, sql).map_err(|_| "read_only_query_not_supported")?;
    if statements.len() != 1 {
        return Err("read_only_connection".into());
    }
    let Statement::Query(query) = &statements[0] else {
        return Err("read_only_connection".into());
    };
    readonly_query(query)?;
    for token in Tokenizer::new(&dialect, sql)
        .tokenize()
        .map_err(|_| "invalid_sql")?
    {
        let Token::Word(word) = token else {
            continue;
        };
        let name = word.value.to_ascii_uppercase();
        if matches!(name.as_str(), "OPENQUERY" | "OPENROWSET" | "OPENDATASOURCE")
            || (word.quote_style.is_none()
                && matches!(name.as_str(), "INTO" | "NEXT" | "UPDLOCK" | "XLOCK"))
        {
            return Err("read_only_connection".into());
        }
    }
    Ok(())
}

fn readonly_query(query: &AstQuery) -> Result<(), String> {
    if !query.locks.is_empty() {
        return Err("read_only_connection".into());
    }
    if let Some(with) = &query.with {
        for cte in &with.cte_tables {
            readonly_query(&cte.query)?;
        }
    }
    readonly_body(&query.body)
}
fn readonly_body(body: &SetExpr) -> Result<(), String> {
    match body {
        SetExpr::Select(select) if select.into.is_none() => Ok(()),
        SetExpr::Query(query) => readonly_query(query),
        SetExpr::SetOperation { left, right, .. } => {
            readonly_body(left)?;
            readonly_body(right)
        }
        SetExpr::Values(_) => Ok(()),
        _ => Err("read_only_connection".into()),
    }
}

struct SqlServer {
    client: Option<TdsClient>,
    read_only: bool,
    timeout: Duration,
    // Drop the database socket before its forwarding process.
    _tunnel: Option<Tunnel>,
    runtime: Runtime,
}

impl SqlServer {
    fn open(config: &ConnectionConfig, cancel: &AtomicBool) -> Result<Self, String> {
        if !config.tls.certificate_pem.is_empty() || !config.tls.private_key_pem.is_empty() {
            return Err("sqlserver_client_certificate_requires_external_identity_files".into());
        }
        let runtime = runtime()?;
        let mut endpoint_config = config.clone();
        if endpoint_config.port == 0 {
            endpoint_config.port = 1433;
        }
        let tunnel = config
            .ssh
            .as_ref()
            .map(|_| Tunnel::open(&endpoint_config, cancel))
            .transpose()?;
        let endpoint = tunnel
            .as_ref()
            .map(Tunnel::endpoint)
            .unwrap_or_else(|| (config.host.clone(), endpoint_config.port));
        let mut options = Config::new();
        options.host(&config.host);
        options.port(endpoint_config.port);
        options.database(&config.database);
        options.authentication(AuthMethod::sql_server(&config.username, &config.password));
        options.application_name("JDE Strata");
        options.client_name("JDE Strata");
        options.readonly(config.read_only);
        options.encryption(if config.tls.mode == "disable" {
            EncryptionLevel::Off
        } else {
            EncryptionLevel::Required
        });
        options.hostname_in_certificate(&config.host);
        if !config.tls.ca_pem.is_empty() {
            options.trust_cert_ca_bundle(config.tls.ca_pem.as_bytes().to_vec());
        }
        let timeout = Duration::from_secs(config.timeout_seconds);
        options.handshake_timeout(Some(timeout));
        options.command_timeout(Some(timeout));
        let client = runtime.block_on(bounded(timeout, cancel, async {
            let tcp = TcpStream::connect((endpoint.0.as_str(), endpoint.1))
                .await
                .map_err(|_| "sqlserver_connection_failed".to_string())?;
            tcp.set_nodelay(true)
                .map_err(|_| "sqlserver_connection_failed".to_string())?;
            Client::connect(options, tcp.compat_write())
                .await
                .map_err(|_| "sqlserver_authentication_or_tls_failed".to_string())
        }))?;
        Ok(Self {
            runtime,
            client: Some(client),
            read_only: config.read_only,
            timeout,
            _tunnel: tunnel,
        })
    }
}

impl Driver for SqlServer {
    fn is_connected(&self) -> bool {
        self.client.is_some()
    }

    fn query(
        &mut self,
        sql: &str,
        params: &[Value],
        limit: usize,
        cancel: &AtomicBool,
    ) -> Result<QueryResult, String> {
        validate_query(sql, params, limit, cancel)?;
        single_sqlserver_statement(sql)?;
        if self.read_only {
            readonly_sqlserver(sql)?;
        }
        let mut client = self.client.take().ok_or("connection_requires_reconnect")?;
        let result = self.runtime.block_on(bounded(
            self.timeout,
            cancel,
            tds_query(&mut client, sql, params, limit),
        ));
        // An interrupted wire operation may leave an unread response or uncertain
        // transaction state. Closing this physical connection rolls it back.
        if result.is_ok() {
            self.client = Some(client);
        }
        result
    }

    fn explain(
        &mut self,
        sql: &str,
        analyze: bool,
        _buffers: bool,
        cancel: &AtomicBool,
    ) -> Result<Value, String> {
        validate_query(sql, &[], 100, cancel)?;
        single_sqlserver_statement(sql)?;
        let statements = Parser::parse_sql(&MsSqlDialect {}, sql)
            .map_err(|_| "sqlserver_statement_not_supported")?;
        if !matches!(
            &statements[0],
            Statement::Query(_)
                | Statement::Insert(_)
                | Statement::Update(_)
                | Statement::Delete(_)
        ) {
            return Err("statement_cannot_be_explained".into());
        }
        if self.read_only {
            readonly_sqlserver(sql)?;
        }
        let mut client = self.client.take().ok_or("connection_requires_reconnect")?;
        let result = self.runtime.block_on(bounded(self.timeout, cancel, async {
            let (enable, disable) = if analyze {
                ("SET STATISTICS XML ON", "SET STATISTICS XML OFF")
            } else {
                ("SET SHOWPLAN_XML ON", "SET SHOWPLAN_XML OFF")
            };
            client
                .simple_query(enable)
                .await
                .map_err(|_| "sqlserver_plan_permission_required")?
                .into_results()
                .await
                .map_err(|_| "sqlserver_plan_failed")?;
            let result = tds_plan(&mut client, sql).await;
            let reset = client
                .simple_query(disable)
                .await
                .map_err(|_| "sqlserver_plan_reset_failed")?
                .into_results()
                .await
                .map_err(|_| "sqlserver_plan_reset_failed");
            reset?;
            result
        }));
        // Even a server error may leave a session-level plan switch enabled.
        if result.is_ok() {
            self.client = Some(client);
        }
        let plan = result?;
        Ok(
            json!({"estimated": !analyze, "analyze": analyze, "format": "sqlserver-xml", "plan": plan}),
        )
    }
}

fn single_sqlserver_statement(sql: &str) -> Result<(), String> {
    let statements = Parser::parse_sql(&MsSqlDialect {}, sql)
        .map_err(|_| "sqlserver_statement_not_supported")?;
    if statements.len() != 1 {
        return Err("single_statement_required".into());
    }
    Ok(())
}

async fn tds_plan(client: &mut TdsClient, sql: &str) -> Result<Vec<String>, String> {
    let mut stream = client
        .simple_query(sql)
        .await
        .map_err(|_| "sqlserver_plan_failed")?;
    let mut plans = Vec::new();
    let mut bytes = 0usize;
    while let Some(item) = stream
        .try_next()
        .await
        .map_err(|_| "sqlserver_plan_failed")?
    {
        if let QueryItem::Row(row) = item {
            for (column, value) in row.cells() {
                if column
                    .name()
                    .eq_ignore_ascii_case("Microsoft SQL Server 2005 XML Showplan")
                    || column.name().eq_ignore_ascii_case("ShowPlanXML")
                {
                    let value = match value {
                        ColumnData::Xml(Some(value)) => value.to_string(),
                        ColumnData::String(Some(value)) => value.to_string(),
                        _ => return Err("invalid_sqlserver_plan".into()),
                    };
                    bytes = bytes.saturating_add(value.len());
                    if bytes > MAX_BYTES || plans.len() >= 128 {
                        return Err("plan_limit_exceeded".into());
                    }
                    plans.push(value);
                }
            }
        }
    }
    if plans.is_empty() {
        return Err("sqlserver_plan_unavailable".into());
    }
    Ok(plans)
}

async fn tds_query(
    client: &mut TdsClient,
    sql: &str,
    params: &[Value],
    limit: usize,
) -> Result<QueryResult, String> {
    let statements = Parser::parse_sql(&MsSqlDialect {}, sql)
        .map_err(|_| "sqlserver_statement_not_supported")?;
    if statements.len() != 1 {
        return Err("single_statement_required".into());
    }
    let mutation = is_sqlserver_dml(&statements[0]);
    // DONE/DONEINPROC counts include work performed by triggers. In particular,
    // a zero-row UPDATE can still fire a trigger that inserts an audit row.
    // Ask the server for the outer statement's own count in the same RPC scope.
    // The newline also prevents a trailing user line comment hiding our suffix.
    let counted_sql =
        mutation.then(|| format!("{sql}\n;SELECT ROWCOUNT_BIG() AS [__strata_affected];"));
    let mut query = Query::new(counted_sql.as_deref().unwrap_or(sql));
    for value in params {
        match value {
            Value::Null => query.bind(Option::<String>::None),
            Value::Bool(value) => query.bind(*value),
            Value::Number(value) if value.is_i64() => {
                query.bind(value.as_i64().ok_or("invalid_parameter")?)
            }
            Value::Number(value) if value.is_u64() => {
                let unsigned = value.as_u64().ok_or("invalid_parameter")?;
                if let Ok(integer) = i64::try_from(unsigned) {
                    query.bind(integer);
                } else {
                    query.bind(tiberius::numeric::Numeric::new_with_scale(
                        i128::from(unsigned),
                        0,
                    ));
                }
            }
            Value::Number(value) => query.bind(value.as_f64().ok_or("invalid_parameter")?),
            Value::String(value) => query.bind(value.as_str()),
            Value::Object(_) => query.bind(binary_parameter(value)?.ok_or("invalid_parameter")?),
            _ => return Err("invalid_parameter".into()),
        }
    }
    if mutation {
        let mut stream = query
            .query(client)
            .await
            .map_err(|_| "sqlserver_query_failed")?;
        let mut count_set = None;
        let mut affected = None;
        let mut count_rows = 0usize;
        while let Some(item) = stream
            .try_next()
            .await
            .map_err(|_| "sqlserver_query_failed")?
        {
            match item {
                QueryItem::Metadata(metadata) => {
                    // Only the last result set may provide the authoritative
                    // value; arbitrary trigger/output result sets are ignored.
                    count_set = (metadata.columns().len() == 1
                        && metadata.columns()[0].name() == "__strata_affected")
                        .then_some(metadata.result_index());
                    affected = None;
                    count_rows = 0;
                }
                QueryItem::Row(row) if count_set == Some(row.result_index()) => {
                    count_rows = count_rows.saturating_add(1);
                    affected = row
                        .try_get::<i64, _>(0)
                        .map_err(|_| "invalid_sqlserver_affected_count")?
                        .and_then(|value| u64::try_from(value).ok());
                }
                _ => {}
            }
        }
        if count_set.is_none() || count_rows != 1 {
            return Err("invalid_sqlserver_affected_count".into());
        }
        return Ok(QueryResult {
            affected: affected.ok_or("invalid_sqlserver_affected_count")?,
            ..Default::default()
        });
    }
    // Administrative/transaction statements don't supply a grid mutation count.
    if !matches!(&statements[0], Statement::Query(_)) {
        let executed = query
            .execute(client)
            .await
            .map_err(|_| "sqlserver_query_failed")?;
        return Ok(QueryResult {
            affected: executed.total(),
            ..Default::default()
        });
    }
    let mut stream = query
        .query(client)
        .await
        .map_err(|_| "sqlserver_query_failed")?;
    let mut result = QueryResult::default();
    while let Some(item) = stream
        .try_next()
        .await
        .map_err(|_| "sqlserver_query_failed")?
    {
        match item {
            QueryItem::Metadata(metadata) if metadata.result_index() == 0 => {
                if metadata.columns().len() > MAX_COLUMNS {
                    return Err("column_limit_exceeded".into());
                }
                result.columns = metadata
                    .columns()
                    .iter()
                    .map(|column| Column {
                        name: column.name().to_owned(),
                        data_type: format!("{:?}", column.column_type()),
                    })
                    .collect();
            }
            QueryItem::Row(row) if row.result_index() == 0 => {
                if result.rows.len() < limit && !result.truncated {
                    let values = row
                        .cells()
                        .map(|(_, value)| tds_value(value))
                        .collect::<Result<Vec<_>, _>>()?;
                    result.push(values, limit)?;
                } else {
                    result.truncated = true;
                }
            }
            _ => result.truncated = true,
        }
    }
    Ok(result)
}

fn is_sqlserver_dml(statement: &Statement) -> bool {
    match statement {
        Statement::Insert(_)
        | Statement::Update(_)
        | Statement::Delete(_)
        | Statement::Merge(_) => true,
        Statement::Query(query) => is_sqlserver_dml_body(&query.body),
        _ => false,
    }
}

fn is_sqlserver_dml_body(body: &SetExpr) -> bool {
    match body {
        SetExpr::Insert(_) | SetExpr::Update(_) | SetExpr::Delete(_) | SetExpr::Merge(_) => true,
        SetExpr::Query(query) => is_sqlserver_dml_body(&query.body),
        _ => false,
    }
}

fn tds_value(value: &ColumnData<'static>) -> Result<Value, String> {
    macro_rules! scalar {
        ($value:expr) => {
            Ok($value.map_or(Value::Null, |value| json!(value)))
        };
    }
    macro_rules! temporal {
        ($ty:ty, $format:expr) => {
            <$ty>::from_sql(value)
                .map(|value| value.map_or(Value::Null, |value| Value::String($format(value))))
                .map_err(|_| "unsupported_column_value".into())
        };
    }
    match value {
        ColumnData::U8(v) => scalar!(v),
        ColumnData::I16(v) => scalar!(v),
        ColumnData::I32(v) => scalar!(v),
        ColumnData::I64(v) => scalar!(v),
        ColumnData::F32(v) => scalar!(v),
        ColumnData::F64(v) => scalar!(v),
        ColumnData::Bit(v) => scalar!(v),
        ColumnData::String(v) => {
            if v.as_ref().is_some_and(|s| s.len() > MAX_BYTES) {
                return Err("column_value_limit_exceeded".into());
            }
            Ok(v.as_ref()
                .map_or(Value::Null, |s| Value::String(s.to_string())))
        }
        ColumnData::Guid(v) => Ok(v.map_or(Value::Null, |v| Value::String(v.to_string()))),
        ColumnData::Numeric(v) => Ok(v.map_or(Value::Null, |v| Value::String(v.to_string()))),
        ColumnData::Xml(v) => Ok(v
            .as_ref()
            .map_or(Value::Null, |v| Value::String(v.to_string()))),
        ColumnData::Binary(v) => {
            if v.as_ref().is_some_and(|v| v.len() > MAX_BYTES / 2) {
                return Err("column_value_limit_exceeded".into());
            }
            Ok(v.as_ref()
                .map_or(Value::Null, |v| json!({"base64": STANDARD.encode(v)})))
        }
        ColumnData::DateTime(_) | ColumnData::SmallDateTime(_) | ColumnData::DateTime2(_) => {
            temporal!(time::PrimitiveDateTime, temporal::timestamp)
        }
        ColumnData::Date(_) => temporal!(time::Date, |date: time::Date| date.to_string()),
        ColumnData::Time(_) => temporal!(time::Time, temporal::clock),
        ColumnData::DateTimeOffset(_) => {
            temporal!(time::OffsetDateTime, temporal::sql_server_offset)
        }
    }
}

struct Oracle {
    connection: Arc<oracle::Connection>,
    read_only: bool,
    timeout: Duration,
    poisoned: bool,
    _tunnel: Option<Tunnel>,
}

fn oracle_descriptor(config: &ConnectionConfig, host: &str, port: u16) -> Result<String, String> {
    // Descriptor metacharacters cannot become arbitrary connection parameters.
    for value in [host, config.host.as_str(), config.database.as_str()] {
        if value.is_empty()
            || value
                .chars()
                .any(|c| c.is_control() || matches!(c, '(' | ')' | '=' | '"' | '\'' | '\\' | ' '))
        {
            return Err("invalid_oracle_endpoint".into());
        }
    }
    let protocol = if config.tls.mode == "disable" {
        "TCP"
    } else {
        "TCPS"
    };
    let security = if config.tls.mode == "disable" {
        ""
    } else {
        "(SECURITY=(SSL_SERVER_DN_MATCH=YES))"
    };
    Ok(format!(
        "(DESCRIPTION=(CONNECT_TIMEOUT={})(TRANSPORT_CONNECT_TIMEOUT={})(RETRY_COUNT=0)(ADDRESS=(PROTOCOL={protocol})(HOST={host})(PORT={port}))(CONNECT_DATA=(SERVICE_NAME={})){})",
        config.timeout_seconds, config.timeout_seconds, config.database, security
    ))
}

impl Oracle {
    fn open(config: &ConnectionConfig, cancel: &AtomicBool) -> Result<Self, String> {
        if !config.tls.ca_pem.is_empty()
            || !config.tls.certificate_pem.is_empty()
            || !config.tls.private_key_pem.is_empty()
        {
            return Err("oracle_tls_requires_instant_client_wallet_configuration".into());
        }
        if config.ssh.is_some() && config.tls.mode != "disable" {
            return Err(
                "oracle_verified_tls_over_ssh_requires_certificate_dn_configuration".into(),
            );
        }
        initialize_oracle_client(&config.oracle_client_path)?;
        let mut endpoint_config = config.clone();
        if endpoint_config.port == 0 {
            endpoint_config.port = 1521;
        }
        let tunnel = config
            .ssh
            .as_ref()
            .map(|_| Tunnel::open(&endpoint_config, cancel))
            .transpose()?;
        let (host, port) = tunnel
            .as_ref()
            .map(Tunnel::endpoint)
            .unwrap_or_else(|| (config.host.clone(), endpoint_config.port));
        let descriptor = oracle_descriptor(config, &host, port)?;
        let mut connection =
            oracle::Connection::connect(&config.username, &config.password, &descriptor)
                .map_err(|_| "oracle_connection_authentication_or_wallet_failed")?;
        connection.set_autocommit(false);
        let connection = Arc::new(connection);
        connection
            .set_call_timeout(Some(Duration::from_secs(config.timeout_seconds)))
            .map_err(|_| "oracle_timeout_configuration_failed")?;
        if cancel.load(Ordering::Acquire) {
            return Err("cancelled".into());
        }
        if config.read_only {
            connection
                .execute("SET TRANSACTION READ ONLY", &[])
                .map_err(|_| "oracle_read_only_transaction_failed")?;
        }
        Ok(Self {
            connection,
            read_only: config.read_only,
            timeout: Duration::from_secs(config.timeout_seconds),
            poisoned: false,
            _tunnel: tunnel,
        })
    }
}

fn transaction_command(sql: &str) -> Option<&'static str> {
    match sql
        .trim()
        .trim_end_matches(';')
        .trim()
        .to_ascii_uppercase()
        .as_str()
    {
        "BEGIN" | "BEGIN TRANSACTION" | "START TRANSACTION" => Some("begin"),
        "COMMIT" | "COMMIT TRANSACTION" => Some("commit"),
        "ROLLBACK" | "ROLLBACK TRANSACTION" => Some("rollback"),
        _ => None,
    }
}

impl Driver for Oracle {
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
        validate_query(sql, params, limit, cancel)?;
        let read_only = self.read_only;
        self.guarded(cancel, |connection| {
            oracle_query(connection, read_only, sql, params, limit, false)
        })
    }

    fn administration(&mut self, sql: &str, cancel: &AtomicBool) -> Result<QueryResult, String> {
        validate_query(sql, &[], 100, cancel)?;
        if self.read_only {
            return Err("read_only_connection".into());
        }
        self.guarded(cancel, |connection| {
            oracle_query(connection, false, sql, &[], 100, true)
        })
    }

    fn explain(
        &mut self,
        sql: &str,
        analyze: bool,
        buffers: bool,
        cancel: &AtomicBool,
    ) -> Result<Value, String> {
        validate_query(sql, &[], 100, cancel)?;
        if self.read_only {
            return Err("oracle_plan_table_write_permission_required".into());
        }
        self.guarded(cancel, |connection| {
            let statement = connection.statement(sql).build().map_err(|_| "oracle_prepare_failed")?;
            if !statement.is_query() && !statement.is_dml() { return Err("statement_cannot_be_explained".into()); }
            drop(statement);
            if analyze { return oracle_actual_plan(connection, sql, buffers); }
            let id = plan_statement_id();
            let result = (|| {
                connection.execute(&format!("EXPLAIN PLAN SET STATEMENT_ID = '{id}' FOR {sql}"), &[]).map_err(|_| "oracle_plan_table_write_permission_required")?;
                let result = oracle_query(connection, false, "SELECT PLAN_TABLE_OUTPUT FROM TABLE(DBMS_XPLAN.DISPLAY('PLAN_TABLE', :1, 'TYPICAL'))", &[Value::String(id)], 1000, false)?;
                Ok(json!({"estimated": true, "analyze": false, "format": "oracle-text", "plan": result}))
            })();
            // Session guarantees there was no existing transaction. EXPLAIN
            // PLAN's own PLAN_TABLE rows are temporary to this operation.
            connection.rollback().map_err(|_| "oracle_plan_cleanup_failed")?;
            result
        })
    }
}

fn plan_statement_id() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    // PLAN_TABLE.STATEMENT_ID is VARCHAR2(30), unlike a 32-byte UUID string.
    format!(
        "strata{time:016x}{:08x}",
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

fn oracle_actual_plan(
    connection: &oracle::Connection,
    sql: &str,
    buffers: bool,
) -> Result<Value, String> {
    let previous: String = connection
        .query_row_as(
            "SELECT VALUE FROM V$PARAMETER WHERE NAME = 'statistics_level'",
            &[],
        )
        .map_err(|_| "oracle_cursor_statistics_permission_required")?;
    if !matches!(previous.as_str(), "ALL" | "TYPICAL" | "BASIC") {
        return Err("oracle_cursor_statistics_configuration_invalid".into());
    }
    connection
        .execute("ALTER SESSION SET STATISTICS_LEVEL = ALL", &[])
        .map_err(|_| "oracle_cursor_statistics_permission_required")?;
    let result = (|| {
        let executed = oracle_query(connection, false, sql, &[], 1000, false)?;
        if executed.truncated {
            return Err("actual_plan_result_limit_exceeded".into());
        }
        let (sql_id, child): (String, i64) = connection.query_row_as("SELECT PREV_SQL_ID, PREV_CHILD_NUMBER FROM V$SESSION WHERE SID = TO_NUMBER(SYS_CONTEXT('USERENV', 'SID'))", &[]).map_err(|_| "oracle_cursor_statistics_permission_required")?;
        let format = if buffers {
            "ALLSTATS LAST"
        } else {
            "TYPICAL +ROWS LAST"
        };
        let plan = oracle_query(
            connection,
            false,
            "SELECT PLAN_TABLE_OUTPUT FROM TABLE(DBMS_XPLAN.DISPLAY_CURSOR(:1, :2, :3))",
            &[json!(sql_id), json!(child), json!(format)],
            1000,
            false,
        )?;
        Ok(
            json!({"estimated": false, "analyze": true, "format": "oracle-text", "plan": plan, "execution": executed, "rolledBack": true}),
        )
    })();
    let restored = connection
        .execute(
            &format!("ALTER SESSION SET STATISTICS_LEVEL = {previous}"),
            &[],
        )
        .map_err(|_| "oracle_statistics_reset_failed");
    let rolled_back = connection
        .rollback()
        .map_err(|_| "oracle_plan_cleanup_failed");
    restored?;
    rolled_back?;
    result
}

impl Oracle {
    fn guarded<T>(
        &mut self,
        cancel: &AtomicBool,
        operation: impl FnOnce(&oracle::Connection) -> Result<T, String>,
    ) -> Result<T, String> {
        if self.poisoned {
            return Err("connection_requires_reconnect".into());
        }
        let done = AtomicBool::new(false);
        let interrupted = AtomicBool::new(false);
        let connection = Arc::clone(&self.connection);
        let timeout = self.timeout;
        let result = std::thread::scope(|scope| {
            scope.spawn(|| {
                let deadline = Instant::now() + timeout;
                while !done.load(Ordering::Acquire) {
                    if cancel.load(Ordering::Acquire) || Instant::now() >= deadline {
                        interrupted.store(true, Ordering::Release);
                        let _ = connection.break_execution();
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
            let result = operation(&connection);
            done.store(true, Ordering::Release);
            result
        });
        if interrupted.load(Ordering::Acquire) {
            self.poisoned = true;
            let _ = self.connection.rollback();
            return Err(if cancel.load(Ordering::Acquire) {
                "cancelled"
            } else {
                "query_timeout"
            }
            .into());
        }
        if matches!(
            result.as_ref().err().map(String::as_str),
            Some(
                "oracle_statistics_reset_failed"
                    | "oracle_plan_cleanup_failed"
                    | "oracle_read_only_transaction_failed"
            )
        ) {
            self.poisoned = true;
        }
        result
    }
}

fn initialize_oracle_client(path: &str) -> Result<(), String> {
    static CLIENT_PATH: Mutex<Option<String>> = Mutex::new(None);
    let mut initialized = CLIENT_PATH
        .lock()
        .map_err(|_| "oracle_client_initialization_failed")?;
    if let Some(selected) = initialized.as_ref() {
        return if selected == path {
            Ok(())
        } else {
            Err("oracle_client_path_change_requires_module_restart".into())
        };
    }
    let mut init = oracle::InitParams::new();
    if !path.is_empty() {
        init.oracle_client_lib_dir(path)
            .map_err(|_| "invalid_oracle_client_path")?;
    }
    init.init().map_err(|_| "oracle_instant_client_required")?;
    *initialized = Some(path.to_owned());
    Ok(())
}

fn oracle_query(
    connection: &oracle::Connection,
    read_only: bool,
    sql: &str,
    params: &[Value],
    limit: usize,
    administration: bool,
) -> Result<QueryResult, String> {
    if let Some(command) = transaction_command(sql) {
        if !params.is_empty() {
            return Err("invalid_transaction_parameters".into());
        }
        match command {
            "commit" => connection.commit().map_err(|_| "oracle_commit_failed")?,
            "rollback" => connection
                .rollback()
                .map_err(|_| "oracle_rollback_failed")?,
            _ => return Ok(QueryResult::default()), // Oracle starts transactions implicitly.
        }
        if read_only {
            connection
                .execute("SET TRANSACTION READ ONLY", &[])
                .map_err(|_| "oracle_read_only_transaction_failed")?;
        }
        return Ok(QueryResult::default());
    }
    if read_only {
        readonly_oracle(sql)?;
    }
    let mut statement = connection
        .statement(sql)
        .fetch_array_size(16)
        .prefetch_rows(1)
        .build()
        .map_err(|_| "oracle_prepare_failed")?;
    if read_only && !statement.is_query() {
        return Err("read_only_connection".into());
    }
    // DDL implicitly commits in Oracle, and PL/SQL may run an autonomous
    // transaction. Both require a separate explicit administrative workflow.
    if (statement.is_ddl() && !administration) || statement.is_plsql() {
        return Err("oracle_implicit_commit_requires_administrative_workflow".into());
    }
    if !statement.is_query() && !statement.is_dml() && !(administration && statement.is_ddl()) {
        return Err("oracle_statement_not_supported".into());
    }
    let values = params
        .iter()
        .map(oracle_bind)
        .collect::<Result<Vec<_>, _>>()?;
    let bound = values
        .iter()
        .map(|value| value.as_ref() as &dyn oracle::sql_type::ToSql)
        .collect::<Vec<_>>();
    if !statement.is_query() {
        statement
            .execute(&bound)
            .map_err(|_| "oracle_query_failed")?;
        return Ok(QueryResult {
            affected: statement
                .row_count()
                .map_err(|_| "oracle_row_count_failed")?,
            ..Default::default()
        });
    }
    let rows = statement.query(&bound).map_err(|_| "oracle_query_failed")?;
    if rows.column_info().len() > MAX_COLUMNS {
        return Err("column_limit_exceeded".into());
    }
    let types = rows
        .column_info()
        .iter()
        .map(|column| column.oracle_type().clone())
        .collect::<Vec<_>>();
    let mut result = QueryResult {
        columns: rows
            .column_info()
            .iter()
            .map(|column| Column {
                name: column.name().to_owned(),
                data_type: column.oracle_type().to_string(),
            })
            .collect(),
        ..Default::default()
    };
    for row in rows {
        let row = row.map_err(|_| "oracle_fetch_failed")?;
        if result.rows.len() >= limit {
            result.truncated = true;
            break;
        }
        let values = types
            .iter()
            .enumerate()
            .map(|(index, kind)| oracle_value(&row, index, kind))
            .collect::<Result<Vec<_>, _>>()?;
        if !result.push(values, limit)? {
            break;
        }
    }
    Ok(result)
}

fn readonly_oracle(sql: &str) -> Result<(), String> {
    // OCI statement classification plus SET TRANSACTION READ ONLY protects table
    // writes. Sequence advancement and inline autonomous routines need an
    // additional exclusion because they are embedded inside SELECT syntax.
    let tokens = Tokenizer::new(&GenericDialect {}, sql)
        .tokenize()
        .map_err(|_| "read_only_query_not_supported")?;
    for token in tokens {
        if let Token::Word(word) = token
            && matches!(
                word.value.to_ascii_uppercase().as_str(),
                "NEXTVAL" | "FUNCTION" | "PROCEDURE"
            )
        {
            return Err("read_only_connection".into());
        }
    }
    Ok(())
}

fn oracle_bind(value: &Value) -> Result<Box<dyn oracle::sql_type::ToSql>, String> {
    Ok(match value {
        Value::Null => Box::new(Option::<String>::None),
        Value::Bool(value) => Box::new(*value),
        Value::Number(value) if value.is_i64() => {
            Box::new(value.as_i64().ok_or("invalid_parameter")?)
        }
        Value::Number(value) if value.is_u64() => {
            Box::new(value.as_u64().ok_or("invalid_parameter")?)
        }
        Value::Number(value) => Box::new(value.as_f64().ok_or("invalid_parameter")?),
        Value::String(value) => Box::new(value.clone()),
        Value::Object(_) => Box::new(binary_parameter(value)?.ok_or("invalid_parameter")?),
        _ => return Err("invalid_parameter".into()),
    })
}

fn oracle_value(
    row: &oracle::Row,
    index: usize,
    kind: &oracle::sql_type::OracleType,
) -> Result<Value, String> {
    use oracle::sql_type::OracleType;
    match kind {
        OracleType::Raw(_) | OracleType::LongRaw => {
            let value: Option<Vec<u8>> = row
                .get(index)
                .map_err(|_| "oracle_value_conversion_failed")?;
            if value
                .as_ref()
                .is_some_and(|value| value.len() > MAX_BYTES / 2)
            {
                return Err("column_value_limit_exceeded".into());
            }
            Ok(value.map_or(
                Value::Null,
                |value| json!({"base64": STANDARD.encode(value)}),
            ))
        }
        OracleType::Boolean => row
            .get::<_, Option<bool>>(index)
            .map(|value| value.map_or(Value::Null, Value::Bool))
            .map_err(|_| "oracle_value_conversion_failed".into()),
        OracleType::BLOB => {
            let value: Option<oracle::sql_type::Blob> = row
                .get(index)
                .map_err(|_| "oracle_value_conversion_failed")?;
            value.map_or(Ok(Value::Null), |value| oracle_lob_preview(value, true))
        }
        OracleType::CLOB => {
            let value: Option<oracle::sql_type::Clob> = row
                .get(index)
                .map_err(|_| "oracle_value_conversion_failed")?;
            value.map_or(Ok(Value::Null), |value| oracle_lob_preview(value, false))
        }
        OracleType::NCLOB => {
            let value: Option<oracle::sql_type::Nclob> = row
                .get(index)
                .map_err(|_| "oracle_value_conversion_failed")?;
            value.map_or(Ok(Value::Null), |value| oracle_lob_preview(value, false))
        }
        OracleType::BFILE | OracleType::Object(_) | OracleType::RefCursor => {
            Err("oracle_lob_or_object_requires_explicit_bounded_projection".into())
        }
        _ => {
            // Text preserves exact Oracle NUMBER precision and timezone metadata.
            let value: Option<String> = row
                .get(index)
                .map_err(|_| "oracle_value_conversion_failed")?;
            if value.as_ref().is_some_and(|value| value.len() > MAX_BYTES) {
                return Err("column_value_limit_exceeded".into());
            }
            Ok(value.map_or(Value::Null, Value::String))
        }
    }
}

fn oracle_lob_preview(value: impl Read, binary: bool) -> Result<Value, String> {
    const PREVIEW_BYTES: usize = 32 * 1024;
    let mut bytes = Vec::new();
    value
        .take((PREVIEW_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "oracle_lob_read_failed")?;
    let truncated = bytes.len() > PREVIEW_BYTES;
    bytes.truncate(PREVIEW_BYTES);
    if binary {
        return Ok(
            json!({"base64": STANDARD.encode(bytes), "truncated": truncated, "kind": "blob"}),
        );
    }
    if !truncated {
        return String::from_utf8(bytes)
            .map(Value::String)
            .map_err(|_| "oracle_lob_encoding_failed".into());
    }
    // At most the final partial codepoint is omitted from a textual preview.
    let valid_end =
        std::str::from_utf8(&bytes).map_or_else(|error| error.valid_up_to(), |text| text.len());
    Ok(
        json!({"preview": String::from_utf8_lossy(&bytes[..valid_end]), "truncated": true, "kind": "clob"}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // Minimal TDS 7.4 wire fixture: no SQL Server installation is required,
    // but production Tiberius still decodes every DONE/metadata/row token.
    async fn read_tds_message(socket: &mut TcpStream) -> Vec<u8> {
        use tokio::io::AsyncReadExt as _;
        let mut message = Vec::new();
        loop {
            let mut header = [0; 8];
            socket.read_exact(&mut header).await.unwrap();
            let size = usize::from(u16::from_be_bytes([header[2], header[3]]));
            assert!(size >= header.len());
            let start = message.len();
            message.resize(start + size - header.len(), 0);
            socket.read_exact(&mut message[start..]).await.unwrap();
            if header[1] & 1 != 0 {
                return message;
            }
        }
    }

    async fn send_tds_message(socket: &mut TcpStream, body: &[u8]) {
        use tokio::io::AsyncWriteExt as _;
        let size = u16::try_from(body.len() + 8).unwrap().to_be_bytes();
        socket
            .write_all(&[0x04, 0x01, size[0], size[1], 0, 0, 1, 0])
            .await
            .unwrap();
        socket.write_all(body).await.unwrap();
    }

    fn tds_done(body: &mut Vec<u8>, token: u8, status: u16, count: u64) {
        body.push(token);
        body.extend(status.to_le_bytes());
        body.extend(0u16.to_le_bytes());
        body.extend(count.to_le_bytes());
    }

    fn tds_count_result(body: &mut Vec<u8>, value: i64) {
        // COLMETADATA: one fixed-width bigint named __strata_affected.
        body.push(0x81);
        body.extend(1u16.to_le_bytes());
        body.extend(0u32.to_le_bytes()); // user type
        body.extend(0u16.to_le_bytes()); // column flags
        body.push(0x7f); // INT8TYPE
        let name: Vec<_> = "__strata_affected".encode_utf16().collect();
        body.push(u8::try_from(name.len()).unwrap());
        for character in name {
            body.extend(character.to_le_bytes());
        }
        body.push(0xd1); // ROW
        body.extend(value.to_le_bytes());
    }

    #[tokio::test]
    async fn sqlserver_mutation_count_ignores_trigger_done_tokens() {
        tokio::time::timeout(Duration::from_secs(5), async {
            for (outer, audit) in [(0i64, 1u64), (1, 1), (2, 9), (3_000_000_000, 1)] {
                let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                    .await
                    .unwrap();
                let endpoint = listener.local_addr().unwrap();
                let fixture = tokio::spawn(async move {
                    let (mut socket, _) = listener.accept().await.unwrap();
                    read_tds_message(&mut socket).await; // PRELOGIN
                    // Encryption NOT_SUPPORTED; this local fixture handles no TLS.
                    send_tds_message(&mut socket, &[1, 0, 6, 0, 1, 0xff, 2]).await;
                    read_tds_message(&mut socket).await; // LOGIN7
                    let mut login = vec![0xad, 10, 0, 1, 0x74, 0, 0, 4, 0, 0, 0, 0, 0];
                    tds_done(&mut login, 0xfd, 0, 0);
                    send_tds_message(&mut socket, &login).await;
                    let rpc = read_tds_message(&mut socket).await;
                    let suffix: Vec<_> = "SELECT ROWCOUNT_BIG() AS [__strata_affected]"
                        .encode_utf16()
                        .flat_map(u16::to_le_bytes)
                        .collect();
                    assert!(rpc.windows(suffix.len()).any(|part| part == suffix));
                    let mut response = Vec::new();
                    // A trigger's audit INSERT and even its own misleading
                    // similarly named result set must not affect grid conflicts.
                    tds_done(&mut response, 0xff, 0x11, audit);
                    tds_count_result(&mut response, 999);
                    tds_done(&mut response, 0xff, 0x11, 1);
                    tds_done(&mut response, 0xff, 0x11, outer as u64);
                    tds_count_result(&mut response, outer);
                    tds_done(&mut response, 0xff, 0x11, 1);
                    tds_done(&mut response, 0xfe, 0, 0);
                    send_tds_message(&mut socket, &response).await;
                });
                let socket = TcpStream::connect(endpoint).await.unwrap();
                let mut options = Config::new();
                options.host("localhost");
                options.authentication(AuthMethod::sql_server("fixture", "fixture"));
                options.encryption(EncryptionLevel::NotSupported);
                let mut client = Client::connect(options, socket.compat_write())
                    .await
                    .unwrap();
                let result = tds_query(
                    &mut client,
                    "UPDATE [dbo].[Target] SET [note]=@P1 WHERE [id]=@P2 AND [note]=@P3 -- comment",
                    &[json!("changed"), json!(1), json!("stale")],
                    100,
                )
                .await
                .unwrap();
                assert_eq!(result.affected, outer as u64);
                assert!(result.rows.is_empty());
                assert!(result.columns.is_empty());
                fixture.await.unwrap();
            }
        })
        .await
        .expect("TDS fixture must finish without waiting for a real server");
    }

    #[test]
    fn sqlserver_read_only_accepts_queries_not_write_escapes() {
        for sql in [
            "SELECT @P1 AS value",
            "WITH a AS (SELECT 1 AS n) SELECT n FROM a",
            "SELECT 'INTO OPENROWSET' AS label",
            "SELECT 1 UNION ALL SELECT 2",
        ] {
            assert!(readonly_sqlserver(sql).is_ok(), "{sql}");
        }
        for sql in [
            "SELECT 1; DELETE FROM items",
            "SELECT * INTO copied FROM items",
            "UPDATE items SET n=1",
            "COMMIT; DELETE FROM items",
            "EXEC some_procedure",
            "WITH a AS (SELECT * INTO copied FROM items) SELECT * FROM a",
            "WITH a AS (DELETE FROM items OUTPUT deleted.id) SELECT * FROM a",
            "BEGIN TRANSACTION",
            "COMMIT",
            "ROLLBACK",
            "SELECT NEXT VALUE FOR sequence",
            "SELECT * FROM OPENQUERY(remote, 'delete from t')",
            "SELECT * FROM items WITH (UPDLOCK)",
        ] {
            assert!(readonly_sqlserver(sql).is_err(), "{sql}");
        }
    }
    #[test]
    fn oracle_transactions_require_an_exact_command() {
        assert_eq!(transaction_command(" COMMIT; "), Some("commit"));
        assert_eq!(transaction_command("BEGIN TRANSACTION"), Some("begin"));
        assert_eq!(transaction_command("COMMIT; DELETE FROM secret"), None);
        assert_eq!(transaction_command("BEGIN delete from secret; END;"), None);
    }
    #[test]
    fn tds_timestamp_preserves_the_original_subhour_offset() {
        use tiberius::ToSql;
        static WHEN: time::OffsetDateTime =
            time::macros::datetime!(2024-03-01 0:01:02.1234567 -0:30);
        assert_eq!(
            tds_value(&WHEN.to_sql()).unwrap(),
            json!("2024-03-01 00:01:02.123456700 -00:30")
        );
        assert_eq!(
            tds_value(&ColumnData::DateTimeOffset(None)).unwrap(),
            Value::Null
        );
    }

    #[test]
    fn native_values_preserve_null_binary_and_decimal() {
        assert_eq!(
            tds_value(&ColumnData::I64(Some(i64::MAX))).unwrap(),
            json!(i64::MAX)
        );
        assert_eq!(tds_value(&ColumnData::String(None)).unwrap(), Value::Null);
        assert_eq!(
            tds_value(&ColumnData::Binary(Some(vec![0, 255].into()))).unwrap(),
            json!({"base64":"AP8="})
        );
        assert_eq!(
            tds_value(&ColumnData::Numeric(Some(
                tiberius::numeric::Numeric::new_with_scale(123456, 3)
            )))
            .unwrap(),
            json!("123.456")
        );
    }
    #[test]
    fn oracle_descriptor_rejects_parameter_injection() {
        let mut config: ConnectionConfig = serde_json::from_value(json!({"id":"a","name":"A","engine":"oracle","host":"db.example","database":"service","username":"test"})).unwrap();
        let descriptor = oracle_descriptor(&config, "db.example", 1521).unwrap();
        assert!(descriptor.contains("PROTOCOL=TCPS"));
        assert!(descriptor.contains("SSL_SERVER_DN_MATCH=YES"));
        config.database = "service)(SECURITY=(SSL_SERVER_DN_MATCH=NO))".into();
        assert!(oracle_descriptor(&config, "db.example", 1521).is_err());
    }

    #[test]
    fn oracle_plan_ids_fit_the_system_table() {
        let first = plan_statement_id();
        assert_eq!(first.len(), 30);
        assert!(first.chars().all(|c| c.is_ascii_alphanumeric()));
        assert_ne!(first, plan_statement_id());
    }

    #[test]
    fn oracle_read_only_blocks_sequence_and_inline_routine_side_effects() {
        assert!(readonly_oracle("SELECT seq.NEXTVAL FROM dual").is_err());
        assert!(
            readonly_oracle(
                "WITH FUNCTION f RETURN NUMBER IS BEGIN RETURN 1; END; SELECT f FROM dual"
            )
            .is_err()
        );
        assert!(readonly_oracle("SELECT 'NEXTVAL FUNCTION' FROM dual -- NEXTVAL").is_ok());
    }

    #[test]
    fn lob_previews_bound_io_and_mark_truncation() {
        let value =
            oracle_lob_preview(std::io::Cursor::new(vec![b'x'; MAX_BYTES * 2]), false).unwrap();
        assert_eq!(value["truncated"], true);
        assert_eq!(value["preview"].as_str().unwrap().len(), 32 * 1024);
        assert_eq!(
            oracle_lob_preview(std::io::Cursor::new("Привет".as_bytes()), false).unwrap(),
            json!("Привет")
        );
    }
}
