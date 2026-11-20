//! The pure speech stages (sub-project 8C, plan Batch B): no I/O, no clocks, no randomness, no
//! ONNX. Every hashed output is bit-identical on macOS arm64, Windows x64, Linux x64 and
//! `wasm32-wasip1` (A0: scalar code, a fixed summation order, `libm::` for transcendentals;
//! `tests/a0.rs` holds the corpus).

#![forbid(unsafe_code)]

/// Bumped in the same commit as any change that moves an A0 hash (`tests/a0/expected.json`).
/// `@finisher/speech`'s analyzer version embeds it (`<semver>+s<SPEECH_VERSION>`), so a bump
/// re-keys every speech artifact. `scripts/check-a0-history.mjs` refuses a moved hash without it.
pub const SPEECH_VERSION: u32 = 4;

pub mod assemble;
pub mod boundary;
pub mod ctc;
pub mod features;
pub mod normalise;
pub mod tdt;
pub mod vad;
pub mod verbalise;
pub mod whisper;
