//! The caption raster (sub-project 6D): shaped caption text drawn into a premultiplied RGBA
//! picture, with animation. Pure: no I/O, no clocks; the transcendentals on the hashed path are
//! `libm::` (`scripts/check-eval-floats.mjs`), and `zeno` never takes `std`
//! (`scripts/check-media-features.mjs`). It links `fin-core` and `fin-text` only; the
//! dependencies land with the task that uses them.

#![forbid(unsafe_code)]
