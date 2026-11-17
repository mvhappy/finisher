//! Plain Rust: the session, the sampling rules and the verdicts, with no JS types, so they run
//! and are tested natively and reproduce the committed hashes on wasm32 (Decision 2).

/// The crate's name as the wasm module's hosts report it.
pub const NAME: &str = "fin-wasm";

/// Image and SVG rasters in the client (Task 10; the main build only: `fin-graphics`).
#[cfg(feature = "main")]
pub mod rasters;
