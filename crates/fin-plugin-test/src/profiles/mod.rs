//! Conformance profiles (spec §7.4; fc §7.3): `command` in 8B, `hook` in 7F, `analyzer` in 8C,
//! `file` in 8L, `content` in 8J, `ui` in 8K, `codec` (decoders and encoders) in 8H; `provider` (8G) and
//! `matte` (8H) arrive with their batches.

pub mod analyzer;
pub mod codec;
pub mod command;
pub mod content;
pub mod file;
pub mod hook;
mod judge;
pub mod output;
pub mod ui;
