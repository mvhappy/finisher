//! The browser's engine (sub-project 6F, Decision 2): one crate, two wasm builds.
//!
//! - the **main** build (`--features main`, the default) runs in the render worker under
//!   `wasm-bindgen --target web`: snapshots, committed ops and evaluation, the compositor on
//!   WebGPU, captions and the image and SVG rasters;
//! - the **worklet** build (`--no-default-features --features worklet`) exports `extern "C"`
//!   functions over a bump arena and imports nothing.
//!
//! Logic lives in [`core`], plain Rust tested natively; `bindings` and `worklet` are thin. It
//! replays the server's committed history and evaluates it, and holds the client's own edits as
//! pending transactions over it until their records return (`core::pending`, #321, arch D50);
//! it never commits: the server does. A drag's candidate edit is a transient overlay over those,
//! drawn and never sent (`core::transient`).

pub mod core;

#[cfg(all(feature = "main", target_arch = "wasm32"))]
pub mod bindings;

#[cfg(feature = "worklet")]
pub mod worklet;
