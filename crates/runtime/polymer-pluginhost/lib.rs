//! Isolated Polymer plugin registry and runtime.
//!
//! Package discovery is kept separate from execution. Every call made through
//! [`runtime::PluginRuntimeHandle`] runs in a fresh curated Deno/V8 isolate owned by this
//! crate, and invocation-scoped resources are destroyed with that isolate.

#![forbid(unsafe_code)]

pub mod actions;
mod cache;
pub mod channel;
mod configuration;
pub mod controller;
pub mod credentials;
mod database;
pub mod digest;
mod download;
pub mod emulator;
pub mod filesystem;
mod firmware;
mod grant;
mod handle;
mod host;
mod ipc;
mod keys;
mod library;
pub mod loading;
mod machine_spec;
pub mod packages;
pub mod platform;
pub mod plugin;
mod plugin_context;
mod plugin_storage;
pub mod runtime;
pub mod scraper;
pub mod secrets;
pub mod theme;
mod unarchive;
