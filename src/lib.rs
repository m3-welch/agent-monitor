//! agent-monitor library: herdr client, harness adapters, the agent tree and
//! the dashboard UI. The binary (`src/main.rs`) adds the CLI and event loop.

pub mod app;
pub mod context;
pub mod dump;
pub mod harness;
pub mod herdr;
pub mod monitor;
pub mod prefs;
pub mod session;
pub mod ui;
