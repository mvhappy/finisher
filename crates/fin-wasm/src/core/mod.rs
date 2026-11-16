//! Plain Rust: the session, the sampling rules and the verdicts, with no JS types, so they run
//! and are tested natively and reproduce the committed hashes on wasm32 (Decision 2).

pub mod session;

/// The crate's name as the wasm module's hosts report it.
pub const NAME: &str = "fin-wasm";
