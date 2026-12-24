//! Message types for Paseo's client and daemon protocol, generated from the original's schemas.
//!
//! Use [`decode`] and [`encode`] rather than `serde_json` directly. They apply the original's
//! checks, skip list items from a newer version as it does, and handle text that JavaScript can
//! send but a Rust `String` cannot hold.

mod check;
mod codec;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
pub mod text;
mod wire;

pub use check::{Issue, SchemaRoot};
pub use codec::{DecodeError, Decoded, decode, encode};
pub use generated::types::*;
pub use wire::{False, Number, True};
