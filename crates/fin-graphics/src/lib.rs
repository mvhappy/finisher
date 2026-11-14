//! Layer rasters (sub-project 6D): a still image, an SVG or a Lottie frame is rasterised once
//! per layer into a premultiplied RGBA picture and handed to both compositors as an input, as
//! decoded video is. Dependencies land with the task that uses them.
//!
//! `image` and `svg` are default-on and pure (they build for `wasm32`); `lottie` is off by
//! default and native only. `image` and `svg` are `#![forbid(unsafe_code)]`; `lottie` alone may
//! hold `unsafe` (the thorvg FFI), so the crate cannot carry the crate-level attribute.

/// PNG, JPEG and WebP decoding (6D Task 13).
#[cfg(feature = "image")]
#[forbid(unsafe_code)]
pub mod image {}

/// SVG sanitising and rasterisation (6D Task 14).
#[cfg(feature = "svg")]
#[forbid(unsafe_code)]
pub mod svg {}

/// Lottie frames through thorvg (6D Task 22); native only.
#[cfg(feature = "lottie")]
pub mod lottie {}
