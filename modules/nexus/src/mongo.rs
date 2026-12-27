//! MongoDB is addressed through typed driver operations. Only fixed diagnostic
//! commands are assembled here; the console never accepts a raw server command.
use crate::Config;
use futures_util::TryStreamExt;
use mongodb::{
    Client, Collection, Database,
    bson::{Bson, Document, doc},
    error::{Error, ErrorKind, WriteFailure},
    options::{ClientOptions, Credential, ServerAddress, Tls, TlsOptions},
};
use serde_json::{Value, json};
use std::time::Duration;

mod query;
#[cfg(test)]
mod tests;
mod write;

type Result<T> = std::result::Result<T, String>;
const MAX_BYTES: usize = 320 * 1024;
const MAX_TIME: Duration = Duration::from_secs(8);
const CONNECT_TIME: Duration = Duration::from_secs(5);

pub struct Mongo {
    client: Client,
    read_only: bool,
    initial_db: String,
}

fn server_code(code: i32) -> &'static str {
    match code {
        13 => "permission_denied",
        18 => "authentication_failed",
        26 => "collection_not_found",
        27 | 67 | 85 | 86 | 197 => "invalid_index",
        48 | 112 => "conflict",
        50 | 262 => "timeout",
        11000 | 11001 | 12582 => "duplicate_key",
        66 | 121 => "invalid_document",
        2 | 9 | 14 | 159 | 168 | 40324 => "invalid_query",
        _ => "database_error",
    }
}

// Neither the server message nor its driver debug representation may cross
// the bridge: either can include connection details or application documents.
fn failure(e: Error) -> String {
    match e.kind.as_ref() {
        ErrorKind::Authentication { .. } => "authentication_failed",
        ErrorKind::InvalidArgument { .. } => "invalid_query",
        ErrorKind::InvalidTlsConfig { .. } => "invalid_connection",
        ErrorKind::Io(_)
        | ErrorKind::ServerSelection { .. }
        | ErrorKind::ConnectionPoolCleared { .. }
        | ErrorKind::DnsResolve { .. } => "connection_failed",
        ErrorKind::Command(c) => server_code(c.code),
        ErrorKind::Write(WriteFailure::WriteError(w)) => server_code(w.code),
        _ => "database_error",
    }
    .to_owned()
}

fn write_failure(e: Error) -> String {
    match e.kind.as_ref() {
        ErrorKind::Write(WriteFailure::WriteError(w)) => server_code(w.code).to_owned(),
        ErrorKind::Command(c) if !matches!(c.code, 50 | 64 | 91 | 189 | 262 | 11600 | 11602) => {
            server_code(c.code).to_owned()
        }
        ErrorKind::Authentication { .. } | ErrorKind::InvalidArgument { .. } => failure(e),
        _ => "write_uncertain".into(),
    }
}

fn database_name(s: &str) -> Result<&str> {
    if s.is_empty()
        || s.len() > 63
        || s.contains(['/', '\\', '.', ' ', '"', '$', '*', '<', '>', ':', '|', '?'])
        || s.chars().any(char::is_control)
    {
        return Err("invalid_database".into());
    }
    Ok(s)
}

fn collection_name(s: &str) -> Result<&str> {
    if s.is_empty() || s.len() > 255 || s.contains('$') || s.chars().any(char::is_control) {
        return Err("invalid_collection".into());
    }
    Ok(s)
}

fn bounded(value: Value) -> Result<Value> {
    if serde_json::to_vec(&value)
        .map_err(|_| "database_error")?
        .len()
        > MAX_BYTES
    {
        return Err("limit_exceeded".into());
    }
    Ok(value)
}

fn client_options(c: &Config, password: &str) -> Result<ClientOptions> {
    if c.host.is_empty()
        || c.port == 0
        || c.host.contains(['@', '/', '\\', '?', '#', ',', '%'])
        || c.host
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
        || (c.username.is_empty() && !password.is_empty())
    {
        return Err("invalid_connection".into());
    }
    if !c.database.is_empty() {
        database_name(&c.database)?;
    }
    // Never parse a URI from a text field or follow replica-set discoveries to
    // endpoints other than the one the user selected.
    let mut options = ClientOptions::builder()
        .hosts(vec![ServerAddress::Tcp {
            host: c.host.clone(),
            port: Some(c.port),
        }])
        .direct_connection(true)
        .app_name("JDE Hubble".to_owned())
        .connect_timeout(CONNECT_TIME)
        .server_selection_timeout(CONNECT_TIME)
        .max_pool_size(3_u32)
        .retry_writes(false)
        .retry_reads(false)
        .build();
    if c.tls {
        options.tls = Some(Tls::Enabled(TlsOptions::default()));
    }
    if !c.username.is_empty() {
        let auth_db = if c.auth_db.is_empty() {
            "admin"
        } else {
            database_name(&c.auth_db)?
        };
        options.credential = Some(
            Credential::builder()
                .username(c.username.clone())
                .password(password.to_owned())
                .source(auth_db.to_owned())
                .build(),
        );
    }
    Ok(options)
}

impl Mongo {
    pub async fn connect(config: &Config, password: &str) -> Result<(Self, Value)> {
        let client = Client::with_options(client_options(config, password)?)
            .map_err(|_| "invalid_connection")?;
        let admin = client.database("admin");
        admin.run_command(doc! {"ping":1}).await.map_err(failure)?;
        let version = match admin.run_command(doc! {"buildInfo":1}).await {
            Ok(info) => info.get_str("version").unwrap_or_default().to_owned(),
            Err(_) => String::new(),
        };
        let session = Self {
            client,
            read_only: config.read_only,
            initial_db: config.database.clone(),
        };
        let mut state = session.databases().await?;
        state["version"] = json!(version);
        Ok((session, bounded(state)?))
    }

    async fn databases(&self) -> Result<Value> {
        let mut names = match self
            .client
            .list_database_names()
            .authorized_databases(true)
            .await
        {
            Ok(result) => result,
            Err(e)
                if !self.initial_db.is_empty()
                    && matches!(e.kind.as_ref(), ErrorKind::Command(c) if c.code == 13) =>
            {
                vec![]
            }
            Err(e) => return Err(failure(e)),
        };
        // Include a chosen, not-yet-created database, so creating the first
        // collection there never requires an implicit write while connecting.
        if !self.initial_db.is_empty() && !names.contains(&self.initial_db) {
            names.push(self.initial_db.clone());
        }
        names.sort_unstable();
        bounded(json!({"databases":names}))
    }

    async fn collections(db: &Database) -> Result<Value> {
        // The authorized name-only mode supports narrow collection grants.
        // Keep the type field for views without transferring view pipelines,
        // collection validators or encryption settings to this process.
        let mut cursor = db
            .run_cursor_command(doc! {
                "listCollections": 1,
                "nameOnly": true,
                "authorizedCollections": true,
                "cursor": {"batchSize": 100},
                "maxTimeMS": MAX_TIME.as_millis() as i64
            })
            .batch_size(100)
            .await
            .map_err(failure)?;
        let (mut collections, mut views) = (Vec::new(), Vec::new());
        let mut bytes = 0;
        while let Some(spec) = cursor.try_next().await.map_err(failure)? {
            let name = spec.get_str("name").map_err(|_| "database_error")?;
            if name.starts_with("system.") {
                continue;
            }
            bytes += name.len() + 3;
            if bytes > MAX_BYTES {
                return Err("limit_exceeded".into());
            }
            if matches!(spec.get_str("type"), Ok("view")) {
                views.push(name.to_owned())
            } else {
                collections.push(name.to_owned())
            }
        }
        collections.sort_unstable();
        views.sort_unstable();
        bounded(json!({"collections":collections,"views":views}))
    }

    pub async fn execute(&mut self, op: &str, args: &Value) -> Result<Value> {
        if op == "databases" {
            return self.databases().await;
        }
        let database = database_name(args["database"].as_str().ok_or("invalid_database")?)?;
        let db = self.client.database(database);
        if op == "collections" {
            return Self::collections(&db).await;
        }
        let name = collection_name(args["collection"].as_str().ok_or("invalid_collection")?)?;
        let coll: Collection<Document> = db.collection(name);
        let result = match op {
            "find" | "aggregate" | "explain" | "count" => {
                query::execute(&db, &coll, op, args).await?
            }
            "indexes" => query::indexes(&coll).await?,
            "schema" => query::schema(&coll).await?,
            "stats" => query::stats(&db, name).await?,
            "insert" | "delete" | "replace" | "create_collection" | "drop_collection"
            | "create_index" | "drop_index" => {
                if self.read_only
                    || matches!(database, "admin" | "local" | "config")
                    || name.starts_with("system.")
                {
                    return Err("read_only".into());
                }
                write::execute(&db, &coll, op, args).await?
            }
            _ => return Err("unknown_operation".into()),
        };
        bounded(result)
    }
}
