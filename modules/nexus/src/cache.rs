//! A single, non-reconnecting Redis 7+ session. All network calls are made on
//! the module worker. The UI can request typed operations, never raw commands.
use crate::Config;
use redis::{
    AsyncConnectionConfig, ConnectionAddr, IntoConnectionInfo, RedisConnectionInfo, RedisError,
    Value as Resp, aio::MultiplexedConnection, cmd,
};
use serde_json::{Value, json};
use std::time::Duration;

mod edit;
#[cfg(test)]
mod tests;

const MAX_BYTES: usize = 320 * 1024;
const MAX_MEMBERS: usize = 1024;
const MAX_NAME: usize = 1024;
type Reply = Result<Value, String>;

pub struct Cache {
    conn: MultiplexedConnection,
    db: String,
    read_only: bool,
    scan_tail: Option<ScanTail>,
}

// SCAN's COUNT is a hint. Preserve excess keys for the next page, including
// when Redis has already returned cursor 0. A page token also contains
// the original cursor and offset so Back works after dropping the tail.
struct ScanTail {
    token: String,
    pattern: String,
    limit: usize,
    remaining: Vec<String>,
    cursor: u64,
}

fn scan_cursor(cursor: &str) -> Result<(u64, usize), String> {
    let (start, offset) = if let Some(token) = cursor.strip_prefix("page-") {
        let (start, offset) = token.split_once('-').ok_or("invalid_cursor")?;
        let offset = offset
            .parse::<usize>()
            .ok()
            .filter(|n| (1..MAX_MEMBERS).contains(n))
            .ok_or("invalid_cursor")?;
        (start, offset)
    } else {
        (cursor, 0)
    };
    Ok((start.parse().map_err(|_| "invalid_cursor")?, offset))
}

fn error(e: RedisError) -> String {
    if e.is_timeout() {
        return "operation_timeout".into();
    }
    if e.kind() == redis::ErrorKind::AuthenticationFailed {
        return "authentication_failed".into();
    }
    if e.is_io_error() {
        return "connection_failed".into();
    }
    match e.code() {
        Some("NOAUTH" | "WRONGPASS") => "authentication_failed",
        Some("NOPERM") => "permission_denied",
        Some("READONLY") => "read_only",
        _ => "redis_error",
    }
    .into()
}

fn info_field<'a>(info: &'a str, field: &str) -> Option<&'a str> {
    info.lines()
        .filter_map(|s| s.split_once(':'))
        .find_map(|(k, v)| (k == field).then_some(v))
}

fn checked(result: Value) -> Reply {
    if serde_json::to_vec(&result)
        .map_err(|_| "invalid_value")?
        .len()
        > MAX_BYTES
    {
        return Err("result_too_large".into());
    }
    Ok(result)
}

fn key(args: &Value) -> Result<&str, String> {
    args["key"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= MAX_NAME)
        .ok_or("invalid_key".into())
}

fn utf8(data: Vec<u8>) -> Result<String, String> {
    String::from_utf8(data).map_err(|_| "unsupported_binary".into())
}

fn text(value: Resp) -> Result<String, String> {
    match value {
        Resp::BulkString(data) => utf8(data),
        Resp::SimpleString(s) => Ok(s),
        _ => Err("redis_error".into()),
    }
}

fn sequence(value: Resp) -> Result<Vec<Resp>, String> {
    if let Resp::Array(items) = value {
        Ok(items)
    } else {
        Err("redis_error".into())
    }
}

fn fields(value: Resp) -> Reply {
    let mut entries = sequence(value)?.into_iter();
    let mut result = serde_json::Map::new();
    while let Some(k) = entries.next() {
        let v = text(entries.next().ok_or("redis_error")?)?;
        // Streams can contain duplicate field names. Do not lose data by
        // silently overwriting one of them when converting to a JSON object.
        if result.insert(text(k)?, Value::String(v)).is_some() {
            return Err("invalid_value".into());
        }
    }
    Ok(Value::Object(result))
}

fn decode(kind: &str, data: Resp) -> Reply {
    match kind {
        "none" => Ok(Value::Null),
        "too_large" => Err("result_too_large".into()),
        "string" => text(data).map(Value::String),
        "list" | "set" => {
            let mut values = sequence(data)?
                .into_iter()
                .map(text)
                .collect::<Result<Vec<_>, _>>()?;
            if kind == "set" {
                values.sort_unstable();
            }
            Ok(json!(values))
        }
        "hash" => fields(data),
        "zset" => {
            let mut entries = sequence(data)?.into_iter();
            let mut result = Vec::new();
            while let Some(item) = entries.next() {
                let score = text(entries.next().ok_or("redis_error")?)?
                    .parse::<f64>()
                    .map_err(|_| "invalid_value")?;
                if !score.is_finite() {
                    return Err("invalid_value".into());
                }
                result.push(json!({"member":text(item)?,"score":score}));
            }
            Ok(Value::Array(result))
        }
        "stream" => {
            let mut result = Vec::new();
            for entry in sequence(data)? {
                let [id, values]: [Resp; 2] =
                    sequence(entry)?.try_into().map_err(|_| "redis_error")?;
                result.push(json!({"id":text(id)?,"fields":fields(values)?}));
            }
            Ok(Value::Array(result))
        }
        _ => Err("redis_type_unsupported".into()),
    }
}

impl Cache {
    pub async fn connect(config: &Config, password: &str) -> Result<(Self, Value), String> {
        let db = match config.database.as_str() {
            "" => 0,
            value => value.parse::<u32>().map_err(|_| "invalid_database")?,
        };
        let addr = if config.tls {
            ConnectionAddr::TcpTls {
                host: config.host.clone(),
                port: config.port,
                insecure: false,
                tls_params: None,
            }
        } else {
            ConnectionAddr::Tcp(config.host.clone(), config.port)
        };
        let mut settings = RedisConnectionInfo::default().set_db(i64::from(db));
        if !config.username.is_empty() {
            if password.is_empty() {
                return Err("authentication_failed".into());
            }
            settings = settings.set_username(&config.username);
        }
        if !password.is_empty() {
            settings = settings.set_password(password);
        }
        let info = addr
            .into_connection_info()
            .map_err(error)?
            .set_redis_settings(settings);
        let options = AsyncConnectionConfig::new()
            .set_connection_timeout(Some(Duration::from_secs(5)))
            .set_response_timeout(Some(Duration::from_secs(8)));
        let mut conn = redis::Client::open(info)
            .map_err(error)?
            .get_multiplexed_async_connection_with_config(&options)
            .await
            .map_err(error)?;
        let server: String = cmd("INFO")
            .arg("SERVER")
            .query_async(&mut conn)
            .await
            .map_err(error)?;
        let version = info_field(&server, "redis_version").ok_or("redis_version_unsupported")?;
        if !matches!(
            version
                .split('.')
                .next()
                .and_then(|v| v.parse::<u32>().ok()),
            Some(7..)
        ) {
            return Err("redis_version_unsupported".into());
        }
        let db = db.to_string();
        let about = json!({"version":version,"databases":[db]});
        Ok((
            Self {
                conn,
                db,
                read_only: config.read_only,
                scan_tail: None,
            },
            about,
        ))
    }

    pub async fn execute(&mut self, op: &str, args: &Value) -> Reply {
        // A tab owns exactly one selected database. Reject stale actions
        // targeting another database rather than implicitly changing SELECT.
        if let Some(db) = args.get("database")
            && db != ""
            && db != self.db.as_str()
        {
            return Err("invalid_database".into());
        }
        match op {
            "scan" => self.scan(args).await,
            "redis_get" => self.get(key(args)?).await,
            "redis_stats" => self.stats().await,
            "redis_set" | "redis_ttl" | "redis_delete" => self.edit(op, args).await,
            _ => Err("invalid_request".into()),
        }
    }

    async fn stats(&mut self) -> Reply {
        let (keys, info): (u64, String) = redis::pipe()
            .cmd("DBSIZE")
            .cmd("INFO")
            .arg(&["SERVER", "MEMORY", "CLIENTS", "STATS"])
            .query_async(&mut self.conn)
            .await
            .map_err(error)?;
        let number = |name| info_field(&info, name).and_then(|s| s.parse::<u64>().ok());
        checked(
            json!({"stats":{"version":info_field(&info,"redis_version"),"database":self.db,
            "keys":keys,"usedMemory":number("used_memory"),"connectedClients":number("connected_clients"),
            "uptimeSeconds":number("uptime_in_seconds"),"opsPerSecond":number("instantaneous_ops_per_sec")}}),
        )
    }

    async fn get(&mut self, key: &str) -> Reply {
        let (kind, ttl, expires, raw): (String, i64, i64, Resp) = cmd("EVAL_RO")
            .arg(include_str!("cache/read.lua"))
            .arg(1)
            .arg(key)
            .arg(MAX_MEMBERS)
            .arg(MAX_BYTES)
            .query_async(&mut self.conn)
            .await
            .map_err(error)?;
        let value = decode(&kind, raw)?;
        checked(json!({"key":key,"type":kind,"ttlMs":ttl,"expiresAtMs":expires,"value":value}))
    }

    async fn scan(&mut self, args: &Value) -> Reply {
        let limit = match args.get("limit") {
            Some(n) => n
                .as_u64()
                .filter(|n| (1..=100).contains(n))
                .ok_or("invalid_limit")? as usize,
            None => 16,
        };
        let pattern = match args.get("pattern") {
            Some(p) => p
                .as_str()
                .filter(|s| s.len() <= MAX_NAME)
                .ok_or("invalid_pattern")?,
            None => "*",
        };
        let cursor = match args.get("cursor") {
            Some(c) => c.as_str().ok_or("invalid_cursor")?,
            None => "0",
        };
        let (start, offset) = scan_cursor(cursor)?;
        let (next, mut keys) = if let Some(tail) = self
            .scan_tail
            .as_ref()
            .filter(|t| t.token == cursor && t.pattern == pattern && t.limit == limit)
        {
            (tail.cursor, tail.remaining.clone())
        } else {
            let (next, raw): (u64, Vec<Vec<u8>>) = cmd("SCAN")
                .arg(start)
                .arg("MATCH")
                .arg(pattern)
                .arg("COUNT")
                .arg(limit)
                .query_async(&mut self.conn)
                .await
                .map_err(error)?;
            if raw.iter().map(Vec::len).sum::<usize>() > MAX_BYTES || raw.len() > MAX_MEMBERS {
                return Err("result_too_large".into());
            }
            let keys = raw
                .into_iter()
                .skip(offset)
                .map(utf8)
                .collect::<Result<Vec<_>, _>>()?;
            (next, keys)
        };
        let tail = if keys.len() > limit {
            Some(ScanTail {
                token: format!("page-{start}-{}", offset + limit),
                pattern: pattern.into(),
                limit,
                remaining: keys.split_off(limit),
                cursor: next,
            })
        } else {
            None
        };
        let cursor = tail
            .as_ref()
            .map(|t| t.token.clone())
            .unwrap_or_else(|| next.to_string());
        let reply = checked(json!({"keys":keys,"cursor":cursor}))?;
        self.scan_tail = tail;
        Ok(reply)
    }
}
