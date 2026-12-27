//! Voyager's gRPC and Data clients. A request runs on the module's worker thread.
//! Its deadline includes DNS, TLS, discovery, uploads, and all response messages.
#![forbid(unsafe_code)]

mod data;
mod grpc;

use serde_json::{Value, json};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::Receiver,
};
use std::time::{Duration, Instant};

const MAX_BODY: usize = 384 * 1024;
const MAX_INPUT: usize = 512 * 1024;
const POLL: Duration = Duration::from_millis(10);

type Reply = Result<Value, String>;

pub fn run(
    req: &Value,
    cancel: &AtomicBool,
    input: &Receiver<Value>,
    emit: &mut dyn FnMut(Value),
) -> Reply {
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    let started = Instant::now();
    let timeout = Duration::from_millis(
        req["timeoutMs"]
            .as_u64()
            .unwrap_or(30_000)
            .clamp(1, 600_000),
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(error)?;
    let result = runtime.block_on(async {
        let operation = async {
            match req["protocol"].as_str() {
                Some("grpc") => grpc::call(req, input, emit, timeout).await,
                Some("data") => data::query(req, emit).await,
                _ => Err("Expected grpc or data".into()),
            }
        };
        tokio::select! {
            result = operation => result,
            _ = tokio::time::sleep(timeout) => Err("Request timed out".into()),
            _ = async { while !cancel.load(Ordering::Acquire) { tokio::time::sleep(POLL).await; } } =>
                Err("Cancelled".into()),
        }
    });
    // The OS resolver can outlive a cancelled connection attempt.
    runtime.shutdown_background();
    let mut reply = result?;
    reply["elapsedMs"] = json!(started.elapsed().as_millis());
    Ok(reply)
}

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn text(field: &Value) -> &str {
    field.as_str().unwrap_or_default()
}

fn reply(status: i32, status_text: &str, headers: Value, body: String) -> Reply {
    if body.len() > MAX_BODY {
        return Err("Response exceeds 384 KiB".into());
    }
    Ok(json!({
        "status":status, "statusText":status_text, "headers":headers,
        "bytes":body.len(), "body":body
    }))
}
