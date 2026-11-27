//! Layer rasters (sub-project 6D): a still image, an SVG or a Lottie frame is rasterised once
//! per layer into a premultiplied RGBA picture and handed to both compositors as an input, as
//! decoded video is. Dependencies land with the task that uses them.
//!
//! `image` and `svg` are default-on and pure (they build for `wasm32`); `lottie` is off by
//! default and native only, its pure part (`lottie-plan`) builds for `wasm32` too. `image` and
//! `svg` are `#![forbid(unsafe_code)]`; `lottie` alone may hold `unsafe` (the thorvg FFI, in
//! `lottie/tvg.rs`), so the crate cannot carry the crate-level attribute.

#[cfg(feature = "image")]
#[forbid(unsafe_code)]
pub mod image;

#[cfg(feature = "svg")]
#[forbid(unsafe_code)]
pub mod svg;

/// Lottie templates (6D Tasks 22–23): the pure plan (`lottie-plan`, wasm32 too) and frames
/// through thorvg (`lottie`, native only).
#[cfg(feature = "lottie-plan")]
pub mod lottie;
