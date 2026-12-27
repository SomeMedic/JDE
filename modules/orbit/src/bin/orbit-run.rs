//! Compatibility entry point for existing scripts and Cargo invocations.
#![forbid(unsafe_code)]
mod runner;
include!("runner/cli.rs");
