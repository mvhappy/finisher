//! The compositor (sub-project 6 spec §5, §18): geometry, coverage, mip levels (shared by both
//! compositors), the CPU reference compositor (`reference`, the oracle, feature `reference`)
//! and the wgpu render graph (`Gpu`, `Compositor`), checked against the reference within T1
//! (`compare`). Linked only by `fin-workers` (and `fin-wasm` later). The wgpu half is not built
//! for WASI, where only the reference runs. One encode path drives it natively (blocking) and
//! in the browser (`async`, wasm32 only: `Gpu::open_web`, `Compositor::render_readback` and,
//! onto a canvas, `Compositor::render_to_canvas`; pictures already on the GPU are
//! `Picture::Texture`). An export's frame (6E): `export_nv12` (CPU NV12 of
//! a render) and `letterbox` (the picture in the template's frame on black).

#![deny(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]

pub mod accum;
pub mod adjust;
#[cfg(not(target_os = "wasi"))]
mod blend;
pub mod blend_frames;
#[cfg(not(target_os = "wasi"))]
pub mod clock;
pub mod compare;
pub mod coverage;
#[cfg(not(target_os = "wasi"))]
mod device;
#[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
mod device_web;
#[cfg(not(target_os = "wasi"))]
mod digest;
#[cfg(not(target_os = "wasi"))]
mod drive;
pub mod export_nv12;
/// IEEE binary16 rounding, in `fin-media` with the `.cube` parser that uses it.
pub use fin_media::colour::f16;
pub mod geometry;
#[cfg(not(target_os = "wasi"))]
mod gpu;
#[cfg(not(target_os = "wasi"))]
mod gpu_pass;
pub mod group;
#[cfg(not(target_os = "wasi"))]
mod ingest;
#[cfg(not(target_os = "wasi"))]
mod layer;
pub mod letterbox;
#[cfg(not(target_os = "wasi"))]
#[allow(unsafe_code)]
mod luid;
/// The `.cube` parser, in `fin-media` so pack validation links it without the compositor.
pub use fin_media::colour::lut_cube;
pub mod matte_track;
pub mod memory;
#[cfg(not(target_os = "wasi"))]
pub mod metal_archive;
#[cfg(not(target_os = "wasi"))]
mod mipgen;
pub mod mips;
pub mod nv12;
#[cfg(not(target_os = "wasi"))]
pub mod open;
mod output;
#[cfg(not(target_os = "wasi"))]
mod pick;
mod picture;
#[cfg(not(target_os = "wasi"))]
mod pin;
#[cfg(not(target_os = "wasi"))]
mod pipelines;
pub mod placement;
#[cfg(not(target_os = "wasi"))]
mod pool;
#[cfg(not(target_os = "wasi"))]
mod readback;
#[cfg(feature = "reference")]
pub mod reference;
pub mod scale;
#[cfg(not(target_os = "wasi"))]
mod scratch;
mod source;
#[cfg(not(target_os = "wasi"))]
mod stage_inputs;
pub mod stages;
#[cfg(not(target_os = "wasi"))]
mod surface;
#[cfg(not(target_os = "wasi"))]
mod timing;
pub mod transition;
#[cfg(not(target_os = "wasi"))]
mod warm;

#[cfg(not(target_os = "wasi"))]
pub use device::{AdapterChoice, AdapterSummary, Gpu, driver_id, driver_major, is_mesa, map_error};
#[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
pub use device_web::Canvas;
#[cfg(not(target_os = "wasi"))]
pub use digest::shader_digest;
/// Test hooks for the two drivers (feature `testing`).
#[cfg(all(feature = "testing", not(target_os = "wasi")))]
pub use drive::testing;
#[cfg(not(target_os = "wasi"))]
pub use gpu::{Compositor, Stage};
#[cfg(not(target_os = "wasi"))]
pub use pick::{AdapterFacts, Pick, pick, pick_pinned};
#[cfg(not(target_os = "wasi"))]
pub use pin::{AdapterPin, GpuRequest, backend_name};
#[cfg(not(target_os = "wasi"))]
pub use pool::PoolStats;
#[cfg(not(target_os = "wasi"))]
pub use surface::RenderReport;
#[cfg(not(target_os = "wasi"))]
pub use timing::{GPU_TIMING_SLOTS, NO_TIMESTAMP_QUERY};
/// The wgpu the compositor's API speaks (`Gpu::open_web`'s canvas format, Task 9's textures).
#[cfg(not(target_os = "wasi"))]
pub use wgpu;

pub use accum::Start;
pub use coverage::coverage;
pub use geometry::{RectF64, base_box, crop_quad, invert, layer_matrix, transform_point};
pub use matte_track::MatteKey;
pub use mips::mip_level;
pub use nv12::Nv12Frame;
pub use output::{RenderOutput, Skipped};
#[cfg(not(target_os = "wasi"))]
pub use picture::TexturePicture;
pub use picture::{
    FramePair, PartPicture, Picture, PictureProvider, RgbaColour, RgbaPicture, caption_quads,
};
pub use scale::scale_level;
pub use source::{LayerIssue, SourceFrame, SourceProvider};
pub use stages::{Lut3d, MattePicture};
