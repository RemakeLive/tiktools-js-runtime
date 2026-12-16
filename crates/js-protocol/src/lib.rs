//! Transport independent, versioned JS commands. No VM values cross the boundary.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashMap, path::PathBuf};
pub const ABI: u32 = 1;
pub const MAX_FRAME: usize = 40 * 1024 * 1024;
#[derive(Serialize, Deserialize)]
pub struct Plugin {
    pub name: String,
    pub version: String,
    pub directory: PathBuf,
    pub entry: String,
    pub aliases: HashMap<String, PathBuf>,
    pub events: bool,
}
#[derive(Serialize, Deserialize)]
pub enum Request {
    Validate {
        source: String,
    },
    Evaluate {
        source: String,
        event: Value,
        inputs: Value,
    },
    Scoped {
        source: String,
        event: Value,
    },
    Create(Plugin),
    Call {
        request: Value,
        context: Value,
    },
    Pump,
    Destroy,
}
#[derive(Serialize, Deserialize)]
pub enum Notification {
    Cancelled,
    Wake,
    Emit(Value),
    EmitMany(Value),
    Log(String),
    Console { level: String, text: String },
}
pub type Reply = Result<Value, String>;
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopedScriptLimits {
    pub source_bytes: usize,
    pub result_bytes: usize,
    pub max_depth: usize,
    pub max_nodes: usize,
    pub max_intents: usize,
    pub max_log_entries: usize,
    pub max_log_bytes: usize,
    pub max_log_entry_bytes: usize,
    pub memory_bytes: usize,
    pub stack_bytes: usize,
    pub wall_clock_ms: u64,
    pub max_interrupts: u32,
    pub max_pending_jobs: usize,
    pub max_concurrent_evaluations: usize,
}

/// The private approval policy serializes these same limits into its exact
/// binding. Changing an evaluator limit therefore requires fresh approval.
pub const SCOPED_SCRIPT_LIMITS: ScopedScriptLimits = ScopedScriptLimits {
    source_bytes: 128 * 1024,
    result_bytes: 256 * 1024,
    max_depth: 32,
    max_nodes: 8192,
    max_intents: 64,
    max_log_entries: 40,
    max_log_bytes: 64 * 1024,
    max_log_entry_bytes: 4096,
    memory_bytes: 64 * 1024 * 1024,
    stack_bytes: 512 * 1024,
    wall_clock_ms: 5000,
    max_interrupts: 2_000,
    max_pending_jobs: 2000,
    max_concurrent_evaluations: 4,
};
