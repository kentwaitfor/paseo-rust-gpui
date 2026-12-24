pub mod types;

/// The checks for every message, as written by `tools/protocol-gen`.
pub const SCHEMA: &str = include_str!("schema.json");
