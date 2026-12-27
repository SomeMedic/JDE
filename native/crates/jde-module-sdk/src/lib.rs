//! Build a native JDE module as a standalone Rust executable.
//!
//! The manager launches a fresh process for each command. Call [`serve`] once in `main`.
//! Reserve stdin and stdout for the SDK. Keep secrets out of results, errors and progress events.
//!
//! ```no_run
//! use jde_module_sdk::{json, serve};
//!
//! fn main() -> std::io::Result<()> {
//!     serve(|ctx, invocation| {
//!         ctx.progress(25, if invocation.locale == "ru" { "Старт" } else { "Starting" })?;
//!         ctx.check_cancelled()?;
//!         Ok(json!({ "command": invocation.command }))
//!     })
//! }
//! ```
#![forbid(unsafe_code)]

mod manifest;
mod protocol;
mod runtime;

pub use manifest::{Command, Manifest, Permission, Setting, Surface, Text, valid_id, valid_prompt};
pub use protocol::{
    HostFrame, MAX_FRAME, MAX_WORKSPACE_STATE, ModuleFrame, PROTOCOL, Request, WORKSPACE_CHUNK,
    read_frame, write_frame,
};
pub use runtime::{Context, HttpResponse, Invocation, ProcessOutput, ProjectFile, serve};
pub use serde_json::{Value, json};

#[cfg(test)]
mod tests;
