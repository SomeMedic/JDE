//! Serialized, connection-pinned SQL work. Failed outcomes are never replayed.
use crate::{
    catalog,
    driver::{Driver, QueryResult},
    model::ConnectionConfig,
    mutation::{self, Statement},
    plan,
};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};

struct Review {
    id: String,
    statements: Vec<Statement>,
    generation: u64,
    ddl: bool,
    target: Option<(String, String, String)>,
}

pub struct Session {
    driver: Option<Box<dyn Driver>>,
    config: Option<ConnectionConfig>,
    transaction: &'static str,
    changes: usize,
    generation: u64,
    review_sequence: u64,
    review: Option<Review>,
    history: Vec<Value>,
}
impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub fn new() -> Self {
        Self {
            driver: None,
            config: None,
            transaction: "idle",
            changes: 0,
            generation: 0,
            review_sequence: 0,
            review: None,
            history: Vec::new(),
        }
    }

    pub fn handle(
        &mut self,
        operation: &str,
        args: Value,
        cancel: &AtomicBool,
    ) -> Result<Value, String> {
        if !args.is_object() {
            return Err("invalid_request".into());
        }
        if cancel.load(Ordering::Acquire) {
            return Err("cancelled".into());
        }
        let result = self.dispatch(operation, &args, cancel);
        // PostgreSQL aborts a transaction on server statement errors, including
        // catalog/data/monitoring requests that bypass the SQL editor branch.
        // Client validation failures never reached the backend and do not abort it.
        if !matches!(operation, "connect" | "test_connection")
            && self.transaction == "open"
            && self.config.as_ref().is_some_and(|c| c.engine == "postgres")
            && result
                .as_ref()
                .is_err_and(|e| e == "database_error" || e.starts_with("database_error:"))
        {
            self.transaction = "failed";
        }
        if !matches!(operation, "connect" | "test_connection")
            && result.as_ref().is_err_and(|e| {
                matches!(
                    e.as_str(),
                    "query_cancelled" | "query_timeout" | "cancelled" | "connection_lost"
                ) || self
                    .driver
                    .as_ref()
                    .is_some_and(|driver| !driver.is_connected())
            })
        {
            self.driver = None;
            self.config = None;
            self.review = None;
            self.transaction = if self.transaction == "open" || self.transaction == "failed" {
                "unknown"
            } else {
                "idle"
            };
        }
        result.and_then(|mut value| {
            if !value.is_object() {
                value = json!({"value":value});
            }
            value["transaction"] = self.transaction_value();
            if serde_json::to_vec(&value)
                .map_err(|_| "invalid_result")?
                .len()
                > crate::driver::MAX_BYTES
            {
                return Err("result_limit_exceeded".into());
            }
            Ok(value)
        })
    }

    pub fn status(&self) -> Value {
        json!({"connected":self.driver.is_some(),"connection":self.config,"transaction":self.transaction_value()})
    }

    fn transaction_value(&self) -> Value {
        json!({"state":self.transaction,"changes":self.changes,"generation":self.generation,"connectionId":self.config.as_ref().map(|c|c.id.as_str()),"autoCommit":false})
    }

    fn query(
        &mut self,
        sql: &str,
        params: &[Value],
        limit: usize,
        cancel: &AtomicBool,
    ) -> Result<QueryResult, String> {
        self.driver
            .as_deref_mut()
            .ok_or("not_connected")?
            .query(sql, params, limit, cancel)
    }
    fn ensure_write(&self) -> Result<(), String> {
        if self.config.as_ref().ok_or("not_connected")?.read_only {
            return Err("read_only_connection".into());
        }
        if matches!(self.transaction, "failed" | "unknown") {
            return Err("transaction_requires_rollback".into());
        }
        Ok(())
    }
    fn begin(&mut self, cancel: &AtomicBool) -> Result<(), String> {
        self.ensure_write()?;
        if self.transaction == "open" {
            return Ok(());
        }
        let engine = &self.config.as_ref().unwrap().engine;
        let sql = match engine.as_str() {
            "sqlserver" => "BEGIN TRANSACTION",
            _ => "BEGIN",
        };
        self.query(sql, &[], 1, cancel)?;
        self.transaction = "open";
        self.changes = 0;
        Ok(())
    }
    fn end(&mut self, commit: bool, cancel: &AtomicBool) -> Result<Value, String> {
        if self.transaction == "idle" {
            return Err("no_open_transaction".into());
        }
        if commit && self.transaction != "open" {
            return Err("transaction_requires_rollback".into());
        }
        if commit && self.config.as_ref().is_some_and(|c| c.engine == "postgres") {
            // PostgreSQL accepts COMMIT in an aborted transaction as ROLLBACK.
            // SQLx does not expose that completion tag, so verify backend health
            // before sending COMMIT rather than interpreting transport success.
            if let Err(error) = self.query("SELECT 1", &[], 1, cancel) {
                self.transaction = "failed";
                return Err(error);
            }
        }
        let result = self.query(if commit { "COMMIT" } else { "ROLLBACK" }, &[], 1, cancel);
        match result {
            Ok(_) => {
                let count = self.changes;
                self.transaction = "idle";
                self.changes = 0;
                self.review = None;
                Ok(json!({"committed":commit,"rolledBack":!commit,"changes":count}))
            }
            Err(error) => {
                self.transaction = "unknown";
                self.driver = None;
                self.config = None;
                self.review = None;
                Err(format!("transaction_outcome_unknown:{error}"))
            }
        }
    }
    fn context(&self, args: &Value) -> Result<(String, String, String), String> {
        let config = self.config.as_ref().ok_or("not_connected")?;
        let schema = args["schema"]
            .as_str()
            .unwrap_or(match config.engine.as_str() {
                "sqlite" => "main",
                "postgres" => "public",
                "sqlserver" => "dbo",
                "oracle" => &config.username,
                _ => &config.database,
            });
        let table = args["table"].as_str().ok_or("select_table")?;
        catalog::identifier(&config.engine, schema)?;
        catalog::identifier(&config.engine, table)?;
        Ok((config.engine.clone(), schema.into(), table.into()))
    }
    fn structure(
        &mut self,
        engine: &str,
        schema: &str,
        table: &str,
        cancel: &AtomicBool,
    ) -> Result<Value, String> {
        catalog::structure(
            self.driver.as_deref_mut().ok_or("not_connected")?,
            engine,
            schema,
            table,
            cancel,
        )
    }

    fn dispatch(
        &mut self,
        operation: &str,
        args: &Value,
        cancel: &AtomicBool,
    ) -> Result<Value, String> {
        match operation {
            "connect" | "test_connection" => {
                let mut config: ConnectionConfig = serde_json::from_value(args["config"].clone())
                    .map_err(|_| "invalid_connection")?;
                config.validate()?;
                if operation == "connect" && self.transaction != "idle" && args["confirmed"] != true
                {
                    return Err("transaction_confirmation_required".into());
                }
                let mut driver = open(&config, cancel)?;
                let sql = if config.engine == "oracle" {
                    "SELECT 1 FROM dual"
                } else {
                    "SELECT 1"
                };
                driver.query(sql, &[], 1, cancel)?;
                if operation == "test_connection" {
                    return Ok(
                        json!({"success":true,"engine":config.engine,"readOnly":config.read_only,"tls":config.tls.mode,"ssh":config.ssh.is_some()}),
                    );
                }
                // Credentials belong to the broker and live connection handshake, not session metadata.
                config.password.clear();
                config.tls.private_key_pem.clear();
                if let Some(ssh) = config.ssh.as_mut() {
                    ssh.password.clear();
                    ssh.private_key.clear();
                }
                // Replacement drops the old physical connection, rolling its transaction back.
                self.driver = Some(driver);
                self.config = Some(config.clone());
                self.transaction = "idle";
                self.changes = 0;
                self.review = None;
                self.generation += 1;
                Ok(json!({"connected":true,"connection":config,"readOnly":config.read_only}))
            }
            "disconnect" => {
                if self.transaction != "idle" && args["confirmed"] != true {
                    return Err("transaction_confirmation_required".into());
                }
                let rollback_on_disconnect =
                    matches!(self.transaction, "open" | "failed") && self.driver.is_some();
                let outcome_unknown = self.transaction == "unknown";
                self.driver = None;
                self.config = None;
                if !outcome_unknown {
                    self.transaction = "idle";
                    self.changes = 0;
                }
                self.review = None;
                self.generation += 1;
                Ok(
                    json!({"connected":false,"closed":true,"rollbackOnDisconnect":rollback_on_disconnect,"outcomeUnknown":outcome_unknown}),
                )
            }
            "status" => Ok(self.status()),
            "history" => Ok(json!({"history":self.history})),
            "begin" => {
                self.begin(cancel)?;
                Ok(json!({"begun":true}))
            }
            "commit" | "rollback" => {
                if args["confirmed"] != true {
                    return Err("transaction_confirmation_required".into());
                }
                self.end(operation == "commit", cancel)
            }
            "schema" => {
                let engine = self.config.as_ref().ok_or("not_connected")?.engine.clone();
                catalog::schema(
                    self.driver.as_deref_mut().ok_or("not_connected")?,
                    &engine,
                    cancel,
                )
            }
            "structure" => {
                let (engine, schema, table) = self.context(args)?;
                self.structure(&engine, &schema, &table, cancel)
            }
            "data" => self.data(args, cancel),
            "query" => {
                let sql = args["sql"]
                    .as_str()
                    .filter(|s| s.len() <= 128 * 1024)
                    .ok_or("invalid_sql")?;
                let params = args["params"].as_array().cloned().unwrap_or_default();
                let keyword = plan::first_keyword(sql)?;
                if !matches!(
                    keyword.as_str(),
                    "SELECT"
                        | "WITH"
                        | "INSERT"
                        | "UPDATE"
                        | "DELETE"
                        | "CREATE"
                        | "ALTER"
                        | "DROP"
                        | "EXPLAIN"
                        | "VALUES"
                        | "SHOW"
                        | "PRAGMA"
                ) {
                    return Err("use_transaction_controls".into());
                }
                let config = self.config.as_ref().ok_or("not_connected")?;
                let (engine, read_only, connection_id) =
                    (config.engine.clone(), config.read_only, config.id.clone());
                if matches!(keyword.as_str(), "CREATE" | "ALTER" | "DROP")
                    && !matches!(engine.as_str(), "postgres" | "sqlite")
                {
                    return Err("ddl_implicit_commit_requires_separate_review".into());
                }
                if !read_only {
                    self.begin(cancel)?;
                }
                let start = std::time::Instant::now();
                let result = self.query(sql, &params, limit(args), cancel);
                if result.is_err() && self.transaction == "open" && engine != "postgres" {
                    self.transaction = "failed";
                }
                let result = result?;
                self.changes = self.changes.saturating_add(result.affected as usize);
                // History deliberately omits SQL literals/parameters. Draft storage is opt-in in the UI.
                self.history.insert(0,json!({"operation":keyword,"elapsedMs":start.elapsed().as_millis(),"rows":result.rows.len(),"affected":result.affected,"connectionId":connection_id}));
                self.history.truncate(100);
                let mut value = serde_json::to_value(result).map_err(|_| "invalid_result")?;
                value["elapsedMs"] = json!(start.elapsed().as_millis());
                Ok(value)
            }
            "review_changes" => {
                self.ensure_write()?;
                if self.transaction != "idle" {
                    return Err("finish_open_transaction_first".into());
                }
                let (engine, schema, table) = self.context(args)?;
                let structure = self.structure(&engine, &schema, &table, cancel)?;
                let statements =
                    mutation::statements(&engine, &schema, &table, &structure, &args["changes"])?;
                self.review_sequence += 1;
                let id = format!("review-{}-{}", self.generation, self.review_sequence);
                let result = mutation::review_value(&id, &statements);
                self.review = Some(Review {
                    id,
                    statements,
                    generation: self.generation,
                    ddl: false,
                    target: Some((engine, schema, table)),
                });
                Ok(result)
            }
            "apply_changes" => {
                self.ensure_write()?;
                if self.transaction != "idle" {
                    return Err("finish_open_transaction_first".into());
                }
                let review = self.review.take().ok_or("review_required")?;
                if args["reviewId"] != review.id
                    || review.generation != self.generation
                    || review.ddl
                {
                    return Err("review_expired".into());
                }
                if let Some((engine, schema, table)) = &review.target
                    && matches!(engine.as_str(), "mysql" | "mariadb")
                {
                    let safety = catalog::transaction_safety(
                        self.driver.as_deref_mut().ok_or("not_connected")?,
                        engine,
                        schema,
                        table,
                        cancel,
                    )?;
                    mutation::ensure_transactional(engine, &safety)?;
                }
                self.begin(cancel)?;
                let mut count = 0;
                for statement in review.statements {
                    let result = self.query(&statement.sql, &statement.params, 100, cancel);
                    match result {
                        Ok(result) if result.affected == 1 => {
                            count += 1;
                        }
                        Ok(_) => {
                            self.end(false, cancel)?;
                            return Err("row_conflict_batch_rolled_back".into());
                        }
                        Err(error) => {
                            let rollback = self.end(false, cancel);
                            return Err(if rollback.is_ok() {
                                format!("batch_rolled_back:{error}")
                            } else {
                                "transaction_outcome_unknown".into()
                            });
                        }
                    }
                }
                self.changes = count;
                Ok(json!({"applied":count,"committed":false}))
            }
            "admin_review" => {
                self.ensure_write()?;
                if self.transaction != "idle" {
                    return Err("finish_open_transaction_first".into());
                }
                let sql = args["sql"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty() && s.len() <= 128 * 1024)
                    .ok_or("invalid_sql")?;
                if !matches!(
                    plan::first_keyword(sql)?.as_str(),
                    "CREATE" | "ALTER" | "DROP" | "TRUNCATE" | "COMMENT" | "GRANT" | "REVOKE"
                ) {
                    return Err("administration_statement_required".into());
                }
                if matches!(
                    self.config.as_ref().unwrap().engine.as_str(),
                    "mysql" | "mariadb"
                ) {
                    crate::network::mysql_administration_sql(sql)?;
                } else {
                    let parsed = sqlparser::parser::Parser::parse_sql(
                        &sqlparser::dialect::GenericDialect {},
                        sql,
                    )
                    .map_err(|_| "invalid_sql")?;
                    if parsed.len() != 1 {
                        return Err("one_statement_required".into());
                    }
                }
                self.review_sequence += 1;
                let id = format!("ddl-{}-{}", self.generation, self.review_sequence);
                let statements = vec![Statement {
                    sql: sql.into(),
                    params: Vec::new(),
                }];
                self.review = Some(Review {
                    id: id.clone(),
                    statements: statements.clone(),
                    generation: self.generation,
                    ddl: true,
                    target: None,
                });
                Ok(
                    json!({"reviewId":id,"statements":statements,"implicitCommit":!matches!(self.config.as_ref().unwrap().engine.as_str(),"postgres"|"sqlite"),"requiresConfirmation":true}),
                )
            }
            "admin_apply" => {
                self.ensure_write()?;
                if args["confirmed"] != true {
                    return Err("administration_confirmation_required".into());
                }
                if self.transaction != "idle" {
                    return Err("finish_open_transaction_first".into());
                }
                let review = self.review.take().ok_or("review_required")?;
                if !review.ddl
                    || args["reviewId"] != review.id
                    || review.generation != self.generation
                {
                    return Err("review_expired".into());
                }
                let implicit = !matches!(
                    self.config.as_ref().unwrap().engine.as_str(),
                    "postgres" | "sqlite"
                );
                if !implicit {
                    self.begin(cancel)?;
                }
                let statement = &review.statements[0];
                match self
                    .driver
                    .as_deref_mut()
                    .ok_or("not_connected")?
                    .administration(&statement.sql, cancel)
                {
                    Ok(result) => Ok(
                        json!({"result":result,"executed":true,"implicitCommit":implicit,"committed":implicit}),
                    ),
                    Err(error) => {
                        if !implicit {
                            self.transaction = "failed";
                        }
                        Err(error)
                    }
                }
            }
            "relations" => self.relations(cancel),
            "explain" => {
                let sql = args["sql"]
                    .as_str()
                    .filter(|s| s.len() <= 128 * 1024)
                    .ok_or("invalid_sql")?;
                let engine = self.config.as_ref().ok_or("not_connected")?.engine.clone();
                let analyze = args["analyze"] == true;
                if analyze && args["confirmed"] != true {
                    return Err("analyze_confirmation_required".into());
                }
                if matches!(engine.as_str(), "oracle" | "sqlserver") {
                    if engine == "oracle" {
                        self.ensure_write()?;
                        if self.transaction != "idle" {
                            return Err("finish_open_transaction_first".into());
                        }
                    }
                    if engine == "sqlserver" && analyze && !self.config.as_ref().unwrap().read_only
                    {
                        self.begin(cancel)?;
                    }
                    let result = self.driver.as_deref_mut().unwrap().explain(
                        sql,
                        analyze,
                        args["buffers"] == true,
                        cancel,
                    );
                    if result.is_err() && self.transaction == "open" {
                        self.transaction = "failed";
                    }
                    return result;
                }
                let (query, format) = plan::query(
                    &engine,
                    sql,
                    analyze,
                    args["buffers"] == true,
                    args["confirmed"] == true,
                )?;
                if analyze && !self.config.as_ref().unwrap().read_only {
                    self.begin(cancel)?;
                }
                let result = self.query(&query, &[], 1000, cancel);
                if result.is_err() && self.transaction == "open" && engine != "postgres" {
                    self.transaction = "failed";
                }
                let result = result?;
                Ok(plan::normalized(&result, format, analyze))
            }
            "monitoring" => self.monitoring(cancel),
            _ => Err("unsupported_operation".into()),
        }
    }

    fn data(&mut self, args: &Value, cancel: &AtomicBool) -> Result<Value, String> {
        let (engine, schema, table) = self.context(args)?;
        let structure = self.structure(&engine, &schema, &table, cancel)?;
        let count = limit(args);
        let offset = args["offset"].as_u64().unwrap_or(0);
        if offset > 10_000_000 {
            return Err("page_limit_exceeded".into());
        }
        let mut params = Vec::new();
        let target = catalog::qualified(&engine, &schema, &table)?;
        let mut sql = format!("SELECT * FROM {target}");
        if let Some(filter) = args["filter"].as_object().filter(|f| !f.is_empty()) {
            let column = filter["column"].as_str().ok_or("invalid_filter")?;
            let metadata = structure["columns"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["name"] == column)
                .ok_or("unknown_column")?;
            sql.push_str(" WHERE ");
            sql.push_str(&mutation::equality(
                &engine,
                metadata,
                &filter["value"],
                &mut params,
            )?);
        } else if args["filter"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
        {
            return Err("use_sql_editor_for_expression_filter".into());
        }
        let keys = structure["primaryKey"].as_array().unwrap();
        if !keys.is_empty() {
            let order = keys
                .iter()
                .filter_map(Value::as_str)
                .map(|name| catalog::identifier(&engine, name))
                .collect::<Result<Vec<_>, _>>()?
                .join(", ");
            sql.push_str(&format!(" ORDER BY {order}"));
        } else if engine == "sqlserver" {
            sql.push_str(" ORDER BY (SELECT NULL)");
        }
        if matches!(engine.as_str(), "oracle" | "sqlserver") {
            sql.push_str(&format!(
                " OFFSET {offset} ROWS FETCH NEXT {} ROWS ONLY",
                count + 1
            ));
        } else {
            sql.push_str(&format!(" LIMIT {} OFFSET {offset}", count + 1));
        }
        let result = self.query(&sql, &params, count, cancel)?;
        let has_more = result.truncated;
        let mut value = serde_json::to_value(result).map_err(|_| "invalid_result")?;
        value["editable"] =
            json!(structure["editable"] == true && !self.config.as_ref().unwrap().read_only);
        value["primaryKey"] = structure["primaryKey"].clone();
        value["structure"] = structure;
        value["offset"] = json!(offset);
        value["limit"] = json!(count);
        value["hasMore"] = json!(has_more);
        Ok(value)
    }

    fn relations(&mut self, cancel: &AtomicBool) -> Result<Value, String> {
        let engine = self.config.as_ref().ok_or("not_connected")?.engine.clone();
        let schema = catalog::schema(self.driver.as_deref_mut().unwrap(), &engine, cancel)?;
        let all = schema["tables"].as_array().unwrap();
        let mut tables = Vec::new();
        let mut relationships = Vec::new();
        let mut bytes = 1024usize;
        let mut truncated = all.len() > 64;
        for table in all.iter().take(64) {
            let schema = catalog::text(table, "schema");
            let name = catalog::text(table, "name");
            let structure = self.structure(&engine, schema, name, cancel)?;
            let node = json!({"schema":schema,"name":name,"columns":structure["columns"]});
            bytes += serde_json::to_vec(&node)
                .map_err(|_| "invalid_result")?
                .len()
                + serde_json::to_vec(&structure["foreignKeys"])
                    .map_err(|_| "invalid_result")?
                    .len();
            if bytes > crate::driver::MAX_BYTES - 2048 {
                truncated = true;
                break;
            }
            tables.push(node);
            relationships.extend(
                structure["foreignKeys"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .cloned(),
            );
        }
        Ok(json!({"tables":tables,"relationships":relationships,"truncated":truncated}))
    }

    fn monitoring(&mut self, cancel: &AtomicBool) -> Result<Value, String> {
        let engine = self.config.as_ref().ok_or("not_connected")?.engine.as_str();
        let sql = match engine {
            "postgres" => {
                "SELECT pid,usename,datname,state,wait_event_type,wait_event,backend_start,xact_start,query_start FROM pg_stat_activity WHERE datname=current_database() ORDER BY pid LIMIT 1000"
            }
            "mysql" | "mariadb" => {
                "SELECT ID,USER,HOST,DB,COMMAND,TIME,STATE FROM information_schema.processlist ORDER BY ID LIMIT 1000"
            }
            "sqlserver" => {
                "SELECT TOP (1000) session_id,status,login_name,host_name,program_name FROM sys.dm_exec_sessions ORDER BY session_id"
            }
            "oracle" => {
                "SELECT sid,serial#,username,status,machine,program FROM v$session FETCH FIRST 1000 ROWS ONLY"
            }
            "sqlite" => {
                "SELECT 'page_count' AS metric,page_count AS value FROM pragma_page_count UNION ALL SELECT 'page_size',page_size FROM pragma_page_size UNION ALL SELECT 'freelist_count',freelist_count FROM pragma_freelist_count"
            }
            _ => return Err("unsupported_engine".into()),
        };
        let result = self.query(sql, &[], 1000, cancel)?;
        Ok(json!({"result":result,"readOnly":true,"requiresDatabasePrivileges":true}))
    }
}

fn limit(args: &Value) -> usize {
    args["limit"].as_u64().unwrap_or(100).clamp(1, 1000) as usize
}
fn open(config: &ConnectionConfig, cancel: &AtomicBool) -> Result<Box<dyn Driver>, String> {
    match config.engine.as_str() {
        "sqlite" => crate::sqlite::open(config, cancel),
        "postgres" | "mysql" | "mariadb" => crate::network::open(config, cancel),
        "sqlserver" | "oracle" => crate::enterprise::open(config, cancel),
        _ => Err("unsupported_engine".into()),
    }
}

#[cfg(test)]
mod tests;
