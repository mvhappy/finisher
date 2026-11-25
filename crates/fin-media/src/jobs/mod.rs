//! Media job params, inputs and results (spec §3.3, §4.2; plan 6A Task 11). Generated into
//! `@finisher/core-types`; the `media` worker family reads them, `fin-node` writes the inputs.
//!
//! - `in/snapshot.json` is a [`JobSnapshot`] (plan 6A Decision 2): the project at
//!   `(branch, rev)`, as `fin-node`'s `snapshot` returns it, with the branch beside it.
//! - `in/manifest.json` is a [`RenderManifest`] (spec §4.2): the input each asset the snapshot
//!   references is read from, and the font inputs captions may use; `in/inputs.json` lists the
//!   inputs and `in/inputs.local.json` binds them where the worker runs ([`inputs`], #327).
//! - `media.look` v1 takes [`LookParams`] and answers [`LookResult`]; each frame is also an
//!   `item` (`"0"`, `"1"`, … in `at` order) whose value is its [`LookFrame`].

//!
//! One module per job family's types: [`look`] (`media.look`), [`caps`]
//! (`media.capabilities` v2, 6B-1), [`probe`] (`media.probeDeep`, 6B-1),
//! [`manifest`] and [`inputs`] (the job inputs), [`proxy`] (`media.proxy`, 6B-1), [`thumbs`] (`media.thumbs`, 6B-1), [`pcm`]
//! (`media.pcm`, 6C), [`wave`] (`media.waveform`, 6C), [`listen`] (`media.listen`, 6C),
//! [`svg_check`] (`media.svgCheck`, 6D), [`template_check`] (`media.templateCheck`, 6D),
//! [`matte`] (`media.matteEncode`, 6D), [`frames`] (`media.frames`, 6B-2), [`render`]
//! (`media.render`, 6E), [`preview_frames`] (`media.previewFrames`, 6F), [`encoder_quality`]
//! (`media.encoderQuality`, 6E Task 30).
//!
//! Each kind is declared once, by its descriptor in [`kinds`] (`kinds/<kind>.rs`, #230).

pub mod caps;
pub mod encoder_quality;
pub mod frames;
pub mod inputs;
pub mod listen;
pub mod look;
pub mod manifest;
pub mod matte;
pub mod media_probe;
pub mod pcm;
pub mod preview_frames;
pub mod probe;
pub mod proxy;
pub mod render;
mod render_report;
pub mod shader_cache;
pub mod svg_check;
pub mod template_check;
pub mod thumbs;
pub mod wave;

pub use caps::*;
pub use encoder_quality::*;
pub use frames::*;
pub use inputs::*;
pub use listen::*;
pub use look::*;
pub use manifest::*;
pub use matte::*;
pub use media_probe::*;
pub use pcm::*;
pub use preview_frames::*;
pub use probe::*;
pub use proxy::*;
pub use render::*;
pub use shader_cache::*;
pub use svg_check::*;
pub use template_check::*;
pub use thumbs::*;
pub use wave::*;

mod kind;
pub use kind::{MediaKind, MediaParams, ParamsCheck};
#[path = "kinds_gen.rs"]
pub mod kinds;

use fin_core::CoreError;
use serde_json::json;

pub(crate) fn invalid(field: &str, message: String) -> CoreError {
    CoreError::new("JOB_PARAMS_INVALID", format!("params.{field}: {message}"))
        .with_details(json!({ "field": field }))
}
