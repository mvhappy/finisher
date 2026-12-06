//! Plain Rust: the session, the sampling rules and the verdicts, with no JS types, so they run
//! and are tested natively and reproduce the committed hashes on wasm32 (Decision 2).

/// Reads for a client store: the entities and what changed (sub-project 9 Task 6).
pub mod changes;
mod changes_compare;
mod changes_trail;
pub mod pending;
mod pending_exact;
mod pending_names;
mod pending_rebase;
mod pending_refs;
mod pending_report;
mod pending_resolve;
mod pending_seen;
mod pending_send;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod pending_tests;
pub mod session;
mod session_writable;
mod tolerant;
pub mod transient;

/// The crate's name as the wasm module's hosts report it.
pub const NAME: &str = "fin-wasm";

/// The caption input limits of the render worker (#860 review).
#[cfg(feature = "main")]
pub mod caption_limits;
/// Caption layers in the browser compositor: the requests, the rasters and their cache (#860).
#[cfg(feature = "main")]
pub mod captions;
#[cfg(feature = "main")]
pub mod codec;
/// The compositor binding's argument checks and refusals (Task 8).
#[cfg(feature = "main")]
pub mod compositor;
#[cfg(feature = "main")]
pub mod demux;
/// Pinned font files fetched through `fonts.url`, for the session's measurer (Task 5).
#[cfg(feature = "main")]
pub mod fonts;
pub mod frames;
#[cfg(feature = "main")]
pub mod gop;
/// Lottie layers through dotlottie-web: the frame, the template and its slots (Task 17; the
/// main build only: `fin-graphics`' pure `lottie-plan`).
#[cfg(feature = "main")]
pub mod lottie_frame;
/// The parity runs' recorded pictures (Task 21; the `parity` build only: the CPU reference).
#[cfg(feature = "parity")]
pub mod parity;
/// Image and SVG rasters in the client (Task 10; the main build only: `fin-graphics`).
#[cfg(feature = "main")]
pub mod rasters;
