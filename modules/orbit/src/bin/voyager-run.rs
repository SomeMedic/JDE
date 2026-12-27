//! Explicit, single-origin Postman collection execution for terminal and CI.
#![forbid(unsafe_code)]
mod runner;
include!("runner/cli.rs");
