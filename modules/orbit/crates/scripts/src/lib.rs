//! Single-use JavaScript context with no host bindings or module loader.
#![forbid(unsafe_code)]

use rquickjs::{CatchResultExt, Context, Function, Promise, Runtime};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const BOOT: &str = concat!(
    "(async (encoded, source) => {\n'use strict';\n",
    include_str!("expect.js"),
    "\n",
    include_str!("schema.js"),
    "\n",
    include_str!("url.js"),
    "\n",
    include_str!("sandbox.js"),
    "\n})"
);
const SCOPES: [&str; 4] = ["environment", "variables", "collectionVariables", "globals"];
const MAX_EVENTS: usize = 100;
const MAX_INPUT: usize = 2 * 1024 * 1024;
const MAX_OUTPUT: usize = 1024 * 1024;
const MAX_SCRIPT: usize = 64 * 1024;
const MAX_TEMPLATE: usize = 32 * 1024;
const MAX_VISUALIZER: usize = 256 * 1024;

fn diagnostic(error: impl std::fmt::Display) -> String {
    format!(
        "JavaScript: {}",
        error.to_string().chars().take(512).collect::<String>()
    )
}

fn evaluate(encoded: String, source: String) -> Result<String, String> {
    let runtime = Runtime::new().map_err(diagnostic)?;
    runtime.set_memory_limit(16 * 1024 * 1024);
    runtime.set_max_stack_size(384 * 1024);
    let deadline = Instant::now() + Duration::from_millis(300);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let context = Context::full(&runtime).map_err(diagnostic)?;
    let result = context.with(|ctx| {
        let boot: Function = ctx.eval(BOOT).catch(&ctx).map_err(diagnostic)?;
        let promise: Promise = boot
            .call((encoded, source))
            .catch(&ctx)
            .map_err(diagnostic)?;
        promise.finish::<String>().catch(&ctx).map_err(diagnostic)
    });
    if Instant::now() >= deadline {
        return Err("Script exceeded the 300 ms time limit".into());
    }
    result
}

fn valid_events(output: &Value) -> bool {
    let valid_tests = output["tests"].as_array().is_some_and(|tests| {
        tests.len() <= MAX_EVENTS
            && tests.iter().all(|test| {
                test["name"].is_string()
                    && test["ok"].is_boolean()
                    && (test["error"].is_null() || test["error"].is_string())
                    && (test["skipped"].is_null() || test["skipped"].is_boolean())
            })
    });
    valid_tests
        && output["logs"].as_array().is_some_and(|logs| {
            logs.len() <= MAX_EVENTS
                && logs.iter().all(|log| {
                    matches!(
                        log["level"].as_str(),
                        Some("log" | "warn" | "debug" | "info" | "error")
                    ) && log["body"].is_string()
                })
        })
}

/// Run one user-approved script. Errors discard all edits.
/// The caller is responsible for consent and validating any changed request before dispatch.
pub fn execute(mut input: Value) -> Result<Value, String> {
    let pre = match input["phase"].as_str() {
        Some("prerequest") => true,
        Some("test") if input["response"].is_object() => false,
        Some("test") => return Err("A test script requires a response".into()),
        _ => return Err("Expected script phase prerequest or test".into()),
    };
    let Value::String(source) = input["script"].take() else {
        return Err("Expected JavaScript source".into());
    };
    if source.len() > MAX_SCRIPT {
        return Err("Script exceeds 64 KiB".into());
    }
    let mut request = input["request"].take();
    if !request.is_object() {
        return Err("Expected a request object".into());
    }
    // Never pass e.g. client private keys in request.options to the VM.
    input["request"] = json!({});
    for key in ["url", "method", "headers", "body", "protocol", "id", "name"] {
        if let Some(value) = request.get(key) {
            input["request"][key] = value.clone();
        }
    }
    for key in SCOPES.into_iter().chain(["iterationData"]) {
        if !input[key].is_null() && !input[key].is_object() {
            return Err(format!("Expected {key} to be an object"));
        }
    }
    let encoded = input.to_string();
    if encoded.len() > MAX_INPUT {
        return Err("Script input exceeds 2 MiB".into());
    }
    let raw = evaluate(encoded, source)?;
    if raw.len() > MAX_OUTPUT {
        return Err("Script output exceeds 1 MiB".into());
    }

    // Treat everything coming out of the VM as untrusted, even our own envelope.
    let mut output: Value = serde_json::from_str(&raw).map_err(diagnostic)?;
    if let Some(view) = output.get("visualizer") {
        if pre {
            return Err("Visualizers require a response".into());
        }
        if !view.is_null() {
            let Some(template) = view["template"].as_str() else {
                return Err("Expected a visualizer template string".into());
            };
            if !view.as_object().is_some_and(|fields| fields.len() == 2)
                || !(view["data"].is_object() || view["data"].is_array())
            {
                return Err("Invalid visualizer data".into());
            }
            if template.len() > MAX_TEMPLATE {
                return Err("Visualizer template exceeds 32 KiB".into());
            }
            if view.to_string().len() > MAX_VISUALIZER {
                return Err("Visualizer output exceeds 256 KiB".into());
            }
        }
    }
    if !output["request"].is_object()
        || !valid_events(&output)
        || !output["skipRequest"].is_boolean()
        || !(output["nextRequest"].is_null()
            || output["nextRequest"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty() && s.len() <= 2048))
        || !SCOPES.iter().all(|key| output[key].is_object())
    {
        return Err("Invalid script result".into());
    }
    if let Some(fields) = output.as_object_mut() {
        fields.retain(|key, _| {
            SCOPES.contains(&key.as_str())
                || matches!(
                    key.as_str(),
                    "request" | "tests" | "logs" | "skipRequest" | "nextRequest" | "visualizer"
                )
        });
    }
    if pre {
        let changes = &mut output["request"];
        for key in ["url", "method", "body", "headers"] {
            let Some(value) = changes.get_mut(key) else {
                continue;
            };
            if key == "headers" {
                if !value
                    .as_object()
                    .is_some_and(|headers| headers.values().all(Value::is_string))
                {
                    return Err("Expected request headers with string values".into());
                }
            } else if !value.is_string() {
                return Err(format!("Expected request {key} to be a string"));
            }
            request[key] = value.take();
        }
    } else {
        output["skipRequest"] = false.into();
    }
    output["request"] = request;
    Ok(output)
}
