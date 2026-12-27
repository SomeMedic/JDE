//! Bounded dispatch between the SDK channel and independently cancellable client sessions.
use jde_module_sdk::{Context, Value, json};
use std::collections::BTreeMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, SyncSender},
};
use std::time::{Duration, Instant};

const MAX_ACTIVE: usize = 6;
const MAX_MESSAGE: usize = 899 * 1024;
type Reply = Result<Value, String>;

struct Job {
    cancel: Arc<AtomicBool>,
    input: SyncSender<Value>,
    output: Receiver<Update>,
}

enum Update {
    Event(Value),
    Final(Reply, Duration),
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

fn run(
    req: &Value,
    cancel: &AtomicBool,
    input: &Receiver<Value>,
    emit: &mut dyn FnMut(Value),
) -> Reply {
    match req["protocol"].as_str() {
        Some("oauth") => orbit_auth::run(req, cancel),
        Some("script") => orbit_scripts::execute(req.clone()),
        Some("http" | "graphql" | "soap" | "sse" | "mcp" | "ai" | "performance") => {
            orbit_http::run(req, cancel, input, emit)
        }
        Some("ws" | "socketio" | "graphql-ws" | "mqtt" | "kafka" | "webhook" | "mock") => {
            orbit_realtime::run(req, cancel, input, emit)
        }
        Some("grpc" | "data") => orbit_rpc::run(req, cancel, input, emit),
        _ => Err("Unknown protocol".into()),
    }
}

impl Job {
    fn spawn(req: Value) -> Result<Self, String> {
        let (input, rx) = mpsc::sync_channel(8);
        let (tx, output) = mpsc::sync_channel(4);
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        std::thread::Builder::new()
            .name("voyager-transport".into())
            .spawn(move || {
                let start = Instant::now();
                let reply = run(&req, &flag, &rx, &mut |event| {
                    if !flag.load(Ordering::Acquire) && tx.send(Update::Event(event)).is_err() {
                        flag.store(true, Ordering::Release);
                    }
                });
                let _ = tx.send(Update::Final(reply, start.elapsed()));
            })
            .map_err(|_| "Cannot start transport")?;
        Ok(Self {
            cancel,
            input,
            output,
        })
    }
}

pub struct Jobs {
    ru: bool,
    active: BTreeMap<String, Job>,
}

impl Jobs {
    pub fn new(ru: bool) -> Self {
        Self {
            ru,
            active: BTreeMap::new(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    pub fn handle(&mut self, ctx: &mut Context<'_>, mut message: Value) -> Result<(), String> {
        let Some(id) = message["id"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 128)
            .map(String::from)
        else {
            return Ok(());
        };
        let action = message["action"].as_str().unwrap_or_default();
        let problem = match action {
            "run" if self.active.contains_key(&id) => return Ok(()),
            "run" if self.active.len() >= MAX_ACTIVE => "Too many active requests",
            "run" => {
                let request = message["request"].take();
                match Job::spawn(request) {
                    Ok(job) => {
                        self.active.insert(id, job);
                        return Ok(());
                    }
                    Err(_) => "Cannot start transport",
                }
            }
            "cancel" => {
                if let Some(job) = self.active.get(&id) {
                    job.cancel.store(true, Ordering::Release);
                }
                return Ok(());
            }
            "finish" | "send" | "subscribe" | "unsubscribe" => {
                let Some(job) = self.active.get(&id) else {
                    return Ok(());
                };
                if job.input.try_send(message).is_ok() {
                    return Ok(());
                }
                self.active.remove(&id);
                "Message queue is full"
            }
            _ => return Ok(()),
        };
        self.result(ctx, &json!(id), Err(problem.into()), Duration::ZERO)
    }

    pub fn drain(&mut self, ctx: &mut Context<'_>) -> Result<(), String> {
        // Give every live protocol a turn, even during a flood from a single stream.
        let mut done = Vec::new();
        for (id, job) in &self.active {
            for _ in 0..4 {
                match job.output.try_recv() {
                    Ok(Update::Event(mut event)) => {
                        if !job.cancel.load(Ordering::Acquire) {
                            event["id"] = json!(id);
                            if !post(ctx, event)? {
                                done.push(id.clone());
                                break;
                            }
                        }
                    }
                    Ok(Update::Final(mut reply, time)) => {
                        if job.cancel.load(Ordering::Acquire) {
                            reply = Err("Cancelled".into())
                        }
                        self.result(ctx, &json!(id), reply, time)?;
                        done.push(id.clone());
                        break;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.result(
                            ctx,
                            &json!(id),
                            Err("Transport stopped".into()),
                            Duration::ZERO,
                        )?;
                        done.push(id.clone());
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                }
            }
        }
        for id in done {
            self.active.remove(&id);
        }
        Ok(())
    }

    pub fn result(
        &self,
        ctx: &mut Context<'_>,
        id: &Value,
        result: Reply,
        time: Duration,
    ) -> Result<(), String> {
        let mut out = match result {
            Ok(mut value) => {
                value["kind"] = json!("result");
                value
            }
            Err(error) => {
                let text = match error.as_str() {
                    "Cancelled" | "cancelled" if self.ru => "Запрос отменён",
                    "permission_denied" if self.ru => {
                        "Доступ запрещён. Проверьте подключение и адрес."
                    }
                    "Too many active requests" if self.ru => "Слишком много одновременных запросов",
                    "Unknown protocol" if self.ru => "Неизвестный протокол",
                    other => other,
                };
                json!({"kind":"error","body":text})
            }
        };
        out["id"] = id.clone();
        if out.get("elapsedMs").is_none() {
            out["elapsedMs"] = json!(time.as_millis());
        }
        post(ctx, out).map(|_| ())
    }
}

fn post(ctx: &mut Context<'_>, event: Value) -> Result<bool, String> {
    if serde_json::to_vec(&event)
        .map_err(|_| "invalid_frame")?
        .len()
        > MAX_MESSAGE
    {
        ctx.post_message(json!({"id":event["id"],"kind":"error","body":"Encoded response exceeds the editor message limit."}))?;
        return Ok(false);
    }
    ctx.post_message(event)?;
    Ok(true)
}
