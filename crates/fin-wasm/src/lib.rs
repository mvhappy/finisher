//! The browser's engine (sub-project 6F, Decision 2): one crate, two wasm builds.
//!
//! - the **main** build (`--features main`, the default) runs in the render worker under
//!   `wasm-bindgen --target web`: snapshots, committed ops and evaluation, the compositor on
//!   WebGPU, captions and the image and SVG rasters;
//! - the **worklet** build (`--no-default-features --features worklet`) exports `extern "C"`
//!   functions over a bump arena and imports nothing.
//!
//! Logic lives in [`core`], plain Rust tested natively; `bindings` and `worklet` are thin. It
//! replays and evaluates, and never commits (the preview is read-only).

pub mod core;

#[cfg(all(feature = "main", target_arch = "wasm32"))]
pub mod bindings;

#[cfg(feature = "worklet")]
pub mod worklet;
