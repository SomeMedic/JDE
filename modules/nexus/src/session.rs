//! A tab owns at most one active database session and one short-lived review.
use crate::{Config, cache::Cache, mongo::Mongo};
use jde_module_sdk::{Value, json};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;
type Reply = Result<Value, String>;

pub struct Job {
    pub operation: String,
    pub args: Value,
    pub credentials: Option<(Config, String)>,
    pub stop: oneshot::Receiver<()>,
}
enum Driver {
    Mongo(Mongo),
    Redis(Cache),
}
impl Driver {
    async fn connect(cfg: &Config, password: &str) -> Result<(Self, Value), String> {
        match cfg.engine.as_str() {
            "mongo" => Mongo::connect(cfg, password)
                .await
                .map(|(c, v)| (Self::Mongo(c), v)),
            "redis" => Cache::connect(cfg, password)
                .await
                .map(|(c, v)| (Self::Redis(c), v)),
            _ => Err("invalid_connection".into()),
        }
    }
    async fn execute(&mut self, op: &str, args: &Value) -> Reply {
        match self {
            Self::Mongo(c) => c.execute(op, args).await,
            Self::Redis(c) => c.execute(op, args).await,
        }
    }
}
struct Review {
    token: String,
    operation: String,
    args: Value,
    created: Instant,
}
#[derive(Default)]
pub struct Session {
    driver: Option<Driver>,
    read_only: bool,
    review: Option<Review>,
    sequence: u64,
}

fn allowed(engine: &str, write: bool, op: &str) -> bool {
    match (engine, write) {
        ("mongo", false) => matches!(
            op,
            "databases"
                | "collections"
                | "find"
                | "count"
                | "aggregate"
                | "explain"
                | "schema"
                | "indexes"
                | "stats"
        ),
        ("mongo", true) => matches!(
            op,
            "insert"
                | "replace"
                | "delete"
                | "create_index"
                | "drop_index"
                | "create_collection"
                | "drop_collection"
        ),
        ("redis", false) => matches!(op, "scan" | "redis_get" | "redis_stats"),
        ("redis", true) => matches!(op, "redis_set" | "redis_ttl" | "redis_delete"),
        _ => false,
    }
}
impl Session {
    fn prepare(&mut self, engine: &str, request: &Value) -> Reply {
        self.review = None;
        if self.read_only {
            return Err("read_only".into());
        }
        let op = request["operation"].as_str().ok_or("invalid_request")?;
        let args = &request["args"];
        if !allowed(engine, true, op) || !args.is_object() {
            return Err("invalid_request".into());
        }
        let before = &args["before"];
        if matches!(op, "replace" | "delete" | "redis_ttl" | "redis_delete") && !before.is_object()
        {
            return Err("invalid_request".into());
        }
        let after = match op {
            "insert" | "replace" => {
                if !args["document"].is_object() {
                    return Err("invalid_document".into());
                }
                args["document"].clone()
            }
            "delete" | "redis_delete" | "drop_index" | "drop_collection" => Value::Null,
            _ => {
                let mut fields = args.clone();
                fields.as_object_mut().unwrap().remove("before");
                fields
            }
        };
        let token = self.sequence.checked_add(1).ok_or("limit_exceeded")?;
        self.sequence = token;
        let preview =
            json!({"operation":op,"token":token.to_string(),"before":before,"after":after});
        if preview.to_string().len() > 448 * 1024 {
            return Err("limit_exceeded".into());
        }
        self.review = Some(Review {
            token: token.to_string(),
            operation: op.into(),
            args: args.clone(),
            created: Instant::now(),
        });
        Ok(preview)
    }
    async fn dispatch(
        &mut self,
        operation: &str,
        args: Value,
        credentials: Option<(Config, String)>,
    ) -> Reply {
        if operation == "disconnect" {
            self.review = None;
            self.driver = None;
            return Ok(json!({"connected":false}));
        }
        if matches!(operation, "test" | "connect") {
            let (config, password) = credentials.ok_or("invalid_connection")?;
            let (driver, info) = Driver::connect(&config, &password).await?;
            if operation == "connect" {
                self.review = None;
                self.read_only = config.read_only;
                self.driver = Some(driver);
            }
            return Ok(info);
        }
        let engine = match self.driver.as_ref().ok_or("not_connected")? {
            Driver::Mongo(_) => "mongo",
            Driver::Redis(_) => "redis",
        };
        if operation == "review" {
            return self.prepare(engine, &args);
        }
        if operation == "discard_review" {
            if self
                .review
                .as_ref()
                .is_some_and(|r| args["token"] == r.token)
            {
                self.review = None;
            }
            return Ok(Value::Null);
        }
        let driver = self.driver.as_mut().ok_or("not_connected")?;
        if operation == "apply" {
            let review = self.review.take().ok_or("invalid_review")?;
            if self.read_only
                || args["token"] != review.token
                || review.created.elapsed() > Duration::from_secs(120)
            {
                return Err("invalid_review".into());
            }
            return driver.execute(&review.operation, &review.args).await;
        }
        if !allowed(engine, false, operation) {
            return Err("unknown_operation".into());
        }
        driver.execute(operation, &args).await
    }
    pub async fn run(&mut self, job: Job) -> Reply {
        let Job {
            operation,
            args,
            credentials,
            stop,
        } = job;
        let write = operation == "apply";
        let timed = tokio::select! {
            biased;
            _ = stop => Err("cancelled".to_owned()),
            r = self.dispatch(&operation, args, credentials) => r,
            _ = tokio::time::sleep(Duration::from_secs(30)) => Err("timeout".to_owned()),
        };
        match timed {
            Ok(v) if v.to_string().len() > 448 * 1024 => Err("limit_exceeded".into()),
            Err(s)
                if write
                    && matches!(
                        s.as_str(),
                        "cancelled"
                            | "timeout"
                            | "operation_timeout"
                            | "write_outcome_unknown"
                            | "write_uncertain"
                    ) =>
            {
                self.review = None;
                self.driver = None;
                Err("write_uncertain".into())
            }
            other => other,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn cancellation_never_replays_an_in_flight_write() {
        let mut session = Session::default();
        let request = json!({"operation":"delete","args":{"before":{"_id":5}}});
        let preview = session.prepare("mongo", &request).unwrap();
        for (operation, expected) in [("find", "cancelled"), ("apply", "write_uncertain")] {
            let (send, stop) = oneshot::channel();
            send.send(()).unwrap();
            let result = session
                .run(Job {
                    operation: operation.into(),
                    args: json!({"token": preview["token"]}),
                    credentials: None,
                    stop,
                })
                .await;
            assert_eq!(result.unwrap_err(), expected);
        }
        assert!(session.review.is_none());
    }

    #[test]
    fn no_direct_writes() {
        for (engine, op) in [
            ("mongo", "replace"),
            ("mongo", "drop_collection"),
            ("redis", "redis_set"),
            ("redis", "redis_ttl"),
        ] {
            assert!(!allowed(engine, false, op));
            assert!(allowed(engine, true, op));
        }
    }
    #[test]
    fn preview_is_owned_and_read_only_has_no_review() {
        let mut s = Session {
            read_only: true,
            ..Session::default()
        };
        let mut r =
            json!({"operation":"replace","args":{"before":{"_id":5},"document":{"_id":5,"foo":1}}});
        assert_eq!(s.prepare("mongo", &r).unwrap_err(), "read_only");
        s.read_only = false;
        let first = s.prepare("mongo", &r).unwrap();
        r["args"]["document"]["foo"] = json!(2);
        assert_eq!(s.review.as_ref().unwrap().args["document"]["foo"], 1);
        assert_ne!(s.prepare("mongo", &r).unwrap()["token"], first["token"]);
        assert!(s.prepare("redis", &r).is_err());
        assert!(s.review.is_none());
    }
}
