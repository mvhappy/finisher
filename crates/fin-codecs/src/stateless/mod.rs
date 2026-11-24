//! Finisher's stateless decoders (6B-2 plan, Decisions 2, 3, 3a, 8): one portable state machine
//! per codec (VP9 and AV1, Tasks 6–7) over the trimmed `cros-codecs` parsers, and the seam to
//! the hardware APIs that decode one picture at a time (D3D11VA now, VA-API with #18).
//!
//! - a [`CodecMachine`] parses each packet and owns the reference slots and the output order;
//! - a [`StatelessBackend`] owns the surfaces and fills its API's buffers from a neutral
//!   [`PictureDesc`];
//! - [`StatelessDecoder`] joins the two: the surface pool (Decision 8), the output queue, the
//!   framing checks and limits before any parser call, and the `catch_unwind` that turns a
//!   parser panic into `MEDIA_CORRUPT {reason: bitstream}` and poisons the machine until the
//!   next keyframe (Global Constraints: untrusted bitstreams; `guard.rs`).
//!
//! Nothing here is `Send` (Decision 3a): a stateless decoder is built and used on its
//! [`crate::DecoderSession`]'s own thread. No `unsafe` in this module.

use std::time::Duration;

use cros_codecs::codec::av1::parser::{FrameHeaderObu, SequenceHeaderObu, Tile};
use cros_codecs::codec::vp9::parser::Header as Vp9Header;
use fin_core::CoreError;

use crate::frame::DecodedFrame;
use crate::traits::BackendId;

// The codec state machines: VP9 (Task 6) and AV1 (Task 7).
#[allow(dead_code)]
pub mod av1;
mod decoder;
mod guard;
mod output;
#[cfg(feature = "testing")]
mod recording;
mod surfaces;
pub mod vp9;

pub use decoder::{Cx, StatelessDecoder};
pub use guard::{Limits, check_unit};
#[cfg(feature = "testing")]
pub use recording::{Call, RecordingBackend};
pub use surfaces::{MAX_SURFACES, MAX_SURFACES_LARGE, OUTPUT_DEPTH, REF_SLOTS};

/// The bound on reference scaling of VP9 (§7.2, `frame_size_with_refs`) and AV1 (7.11.3.3,
/// libaom's `valid_ref_frame_size`): a reference is at most twice the frame and at most 16 times
/// smaller, in each dimension.
pub(crate) fn ref_scalable(size: (u32, u32), reference: (u32, u32)) -> bool {
    let (w, h) = (u64::from(size.0), u64::from(size.1));
    let (rw, rh) = (u64::from(reference.0), u64::from(reference.1));
    2 * w >= rw && 2 * h >= rh && w <= 16 * rw && h <= 16 * rh
}

/// A backend's surface (a texture-array slice on D3D11VA).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SurfaceId(pub u32);

/// What the surfaces hold: 8-bit or 10-bit 4:2:0 (Decision 5: NV12, P010).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceFormat {
    Nv12,
    P010,
}

/// The codec a machine parses: which framing checks run before its parser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    Vp9,
    Av1,
}

/// What a backend needs to decode one picture: the parsed headers and the state machine's
/// reference slots.
#[derive(Debug, Clone, Copy)]
pub struct PictureDesc<'a> {
    pub target: SurfaceId,
    pub coded: (u32, u32),
    pub bit_depth: u8,
    pub codec: CodecPicture<'a>,
}

/// The codec-specific payload of a [`PictureDesc`] (revision 4: the parser keeps reference
/// sizes private, so the machine passes them; DXVA takes VP9's raw segmentation, so no derived
/// table).
#[derive(Debug, Clone, Copy)]
pub enum CodecPicture<'a> {
    Vp9 {
        header: &'a Vp9Header,
        /// The frame's bytes (one frame of a superframe).
        frame: &'a [u8],
        refs: [Option<SurfaceId>; REF_SLOTS],
        ref_sizes: [(u32, u32); REF_SLOTS],
        use_prev_frame_mvs: bool,
    },
    /// Film grain is in `frame`.
    Av1 {
        seq: &'a SequenceHeaderObu,
        frame: &'a FrameHeaderObu,
        refs: [Option<SurfaceId>; REF_SLOTS],
        ref_sizes: [(u32, u32); REF_SLOTS],
    },
}

/// One submission: a VP9 frame, or an AV1 tile group (its OBU's data and tiles).
#[derive(Debug, Clone, Copy)]
pub enum Unit<'a> {
    Vp9 { frame: &'a [u8] },
    Av1 { data: &'a [u8], tiles: &'a [Tile] },
}

/// A hardware API that decodes one picture at a time. Not `Send` (Decision 3a): created and
/// used only on its session's thread.
pub trait StatelessBackend {
    /// `count` surfaces of `format` at `size`; the surfaces of an earlier call are gone.
    fn alloc_surfaces(
        &mut self,
        format: SurfaceFormat,
        size: (u32, u32),
        count: usize,
    ) -> Result<Vec<SurfaceId>, CoreError>;
    fn begin_picture(&mut self, pic: &PictureDesc<'_>) -> Result<(), CoreError>;
    /// One frame (VP9) or tile group (AV1).
    fn submit(&mut self, unit: &Unit<'_>) -> Result<(), CoreError>;
    fn end_picture(&mut self) -> Result<(), CoreError>;
    /// Waits for `s` (under the session deadline) and copies it out as NV12/P010 planes.
    fn download(&mut self, s: SurfaceId, deadline: Duration) -> Result<DecodedFrame, CoreError>;
    fn backend(&self) -> BackendId;
    /// The LUID of the adapter the backend's device is on (`DECODER_HUNG` names it).
    fn device_luid(&self) -> Option<u64> {
        None
    }
}

/// The codec half of a stateless decoder (Tasks 6–7): parses each packet (the framing checks
/// already passed) and drives the backend through [`Cx`]: surfaces, pictures, references and
/// the frames to show, in presentation order.
pub trait CodecMachine {
    fn codec(&self) -> Codec;
    /// `data` starts a stream this machine can decode with no earlier packet (a key frame,
    /// with what a fresh machine needs): where a poisoned decoder is rebuilt.
    fn is_keyframe(&mut self, data: &[u8]) -> bool;
    /// Decodes one packet with presentation time `pts`.
    fn decode(&mut self, data: &[u8], pts: i64, cx: &mut Cx<'_>) -> Result<(), CoreError>;
}
