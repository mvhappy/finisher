//! The media job results `fin look`, `fin listen` and `fin media caps|probe` relay (#771):
//! mirrors of `fin-media`'s wire types as the answers name them, which `fin` cannot depend on,
//! as the model contract (`packages/core-types/schema/fin-core.schema.json`) defines them. A
//! worker's result is stored as it wrote it; the keys #771 renamed are renamed as the answer
//! leaves (`apps/finisherd/src/media/wire-names.ts`, [`super::media_wire`]), and each field says
//! its stored name. Like every declared output they describe and check only (arch D54): no
//! output is built from them. Each refuses unknown keys, so a worker that adds one fails the
//! output check in the tests until its mirror here follows.

use fin_core::Rational;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::commands::media_caps::out::ProbeMedia;
use crate::commands::media_wire_out::{VendorClass, VideoCodec};
use crate::registry_output::Object;

/// The GPU adapter frames were composited on (`GpuAdapter`; numeric ids only).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GpuAdapter {
    pub adapters_seen: u32,
    pub backend: String,
    /// The PCI device id (stored `device`; #771: `device` is a paired device's view elsewhere).
    pub device_id: u32,
    pub device_type: String,
    /// 16 hex digits of a digest of the driver's name and version text; none from before it.
    #[serde(default)]
    pub driver_id: Option<String>,
    #[serde(default)]
    pub driver_major: Option<u32>,
    pub name: String,
    /// How it was chosen (`onlyOne`, `preferredType`, `tieBreak`, `software`, …).
    pub pick: String,
    /// Where a pin came from.
    pub pin_source: String,
    pub pinned: bool,
    pub software: bool,
    /// The PCI vendor id.
    pub vendor: u32,
}

/// One frame of a `media.look` (`LookFrame`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LookFrame {
    pub at: Rational,
    /// The frame's file (stored `file`; #771: `file` is a file's object elsewhere).
    pub path: String,
    pub width: u32,
    pub height: u32,
    /// The plan's BLAKE3, lowercase hex (stored `plan`; #771: `plan` is a review's plan elsewhere).
    pub plan_digest: String,
    /// `proxy` or `original`.
    pub source: String,
    #[serde(default)]
    pub proxy_fallbacks: Option<Vec<LookProxyFallback>>,
    #[serde(default)]
    pub notices: Option<Vec<LookNotice>>,
}

/// An asset whose listed proxy could not be read (`LookProxyFallback`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LookProxyFallback {
    pub asset: String,
    /// `missing`, `changed`, `invalid` or `decode`.
    pub reason: String,
}

/// A proxy that stood in for a gone original (`LookNotice`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LookNotice {
    pub asset: String,
    /// `originalOffline`.
    pub reason: String,
    pub message: String,
}

/// A layer, effect or mask a frame left out (`LookSkipped`): `details` are its code's own facts,
/// an object (an open key beside `code`, `item` and `drawn`, `OPEN_OBJECT_KEYS`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LookSkipped {
    pub at: Rational,
    pub item: String,
    /// The item's kind (`clip`, `caption`, …).
    pub kind: String,
    pub code: String,
    pub details: Object,
    /// The layer itself is in the frame (absent: it is not).
    #[serde(default)]
    pub drawn: Option<bool>,
}

/// What a warm worker reused (`LookStats`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LookStats {
    pub device_reused: bool,
    pub sources_opened: u32,
    pub sources_reused: u32,
    pub worker_jobs: u32,
    /// The job's diagnostics, when on at the worker.
    #[serde(default)]
    pub media: Option<ProbeMedia>,
}

/// One mix's statistics (`ListenStats`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListenStats {
    /// Integrated loudness, LUFS; absent below the gate.
    #[serde(default)]
    pub integrated: Option<f64>,
    /// Loudness range, LU (stored `range`; #771: `range` is a span elsewhere).
    pub loudness_range: f64,
    #[serde(default)]
    pub true_peak: Option<f64>,
    #[serde(default)]
    pub sample_peak: Option<f64>,
    pub clipped: ListenClipped,
    pub silences: Vec<ListenSpan>,
    pub loudest: Vec<ListenMoment>,
}

/// Samples above full scale (`ListenClipped`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListenClipped {
    pub samples: u64,
    /// The first frame holding one, on the timeline (stored `firstAt`; #771: a key ending in
    /// `At` is a wall-clock time).
    #[serde(default)]
    pub first_position: Option<Rational>,
}

/// A span of the timeline, `[from, to)`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListenSpan {
    pub from: Rational,
    pub to: Rational,
}

/// One of the loudest moments: the 3 s window from `at`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListenMoment {
    pub at: Rational,
    pub short_term: f64,
}

/// One track's statistics (`ListenTrack`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListenTrack {
    pub track: String,
    pub stats: ListenStats,
}

/// Something the listen could not hear as planned (`ListenNote`), by its `code`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "code", deny_unknown_fields)]
pub enum ListenNote {
    /// An asset with neither a `pcm48` entry nor a readable original: its items are silent.
    #[serde(rename = "missingSource")]
    MissingSource { asset: String, reason: String },
    /// An item played at a speed WSOLA cannot do well (stored `speed`; #771: `speed` is a
    /// number elsewhere).
    #[serde(rename = "STRETCH_EXTREME", rename_all = "camelCase")]
    StretchExtreme { item: String, item_speed: Rational },
    /// An effect of a kind this engine does not know.
    #[serde(rename = "skippedEffect")]
    SkippedEffect {
        item: String,
        effect: String,
        kind: String,
    },
    /// Samples that were not finite, silenced.
    #[serde(rename = "nonFinite")]
    NonFinite { asset: String, samples: u64 },
}

/// Where the sources were read from (`ListenJobStats`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListenJobStats {
    pub sources_from_cache: u32,
    pub sources_decoded: u32,
    #[serde(default)]
    pub media: Option<ProbeMedia>,
}

/// A source's HDR metadata (`HdrInfo`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HdrInfo {
    #[serde(default)]
    pub mastering: Option<MasteringDisplay>,
    #[serde(default)]
    pub content_light: Option<ContentLight>,
    #[serde(default)]
    pub dolby_vision: Option<DolbyVision>,
}

/// SMPTE ST 2086 mastering display colour volume, in the box's own units.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MasteringDisplay {
    /// `[x, y]` for green, blue, red (stored `primaries`; #771: `primaries` is a colour's name
    /// elsewhere).
    pub display_primaries: [[u16; 2]; 3],
    pub white_point: [u16; 2],
    pub max_luminance: u32,
    pub min_luminance: u32,
}

/// CTA-861.3 content light level, cd/m².
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContentLight {
    pub max_cll: u16,
    pub max_fall: u16,
}

/// A Dolby Vision configuration record.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DolbyVision {
    pub profile: u8,
    pub level: u8,
    pub rpu: bool,
    pub enhancement_layer: bool,
    pub base_layer: bool,
    pub compatibility: u8,
}

/// One line of guidance for a gap (`Guidance`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Guidance {
    /// `hevcExtensions`, `av1Extension`, `gpuDriver`, `codecPlugin`, `laterBatch`, …
    pub code: String,
    pub fix: String,
    /// The batch closing a `laterBatch` gap.
    #[serde(default)]
    pub batch: Option<String>,
    /// `decode` or `encode` (absent: both).
    #[serde(default)]
    pub direction: Option<String>,
}

/// A backend that serves a codec row (`CapBackend`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CapBackend {
    pub name: String,
    pub class: VendorClass,
    /// `decode` or `encode`.
    pub direction: String,
    pub hw: bool,
}

/// One video codec on this machine (`CodecCaps`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodecCaps {
    pub codec: VideoCodec,
    /// The profile the row is about (stored `profile`; #771: `profile` is a number elsewhere).
    #[serde(default)]
    pub codec_profile: Option<String>,
    #[serde(default)]
    pub bit_depth: Option<u8>,
    /// `hw`, `sw` or `none`.
    pub decode: String,
    pub encode: String,
    pub backends: Vec<CapBackend>,
    #[serde(default)]
    pub guidance: Option<Vec<Guidance>>,
}

/// One audio codec on this machine (`AudioCodecCaps`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AudioCodecCaps {
    pub codec: String,
    /// `heAac` (stored `profile`; #771); absent: the codec as a whole.
    #[serde(default)]
    pub codec_profile: Option<String>,
    pub decode: String,
    pub encode: String,
    pub backends: Vec<CapBackend>,
    #[serde(default)]
    pub guidance: Option<Vec<Guidance>>,
}

/// A GPU by numeric ids only (`AdapterId`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdapterId {
    pub vendor_id: u32,
    pub device_id: u32,
    #[serde(default)]
    pub driver_major: Option<u32>,
}

/// A hardware encoder's export quality on this machine (`ExportQuality`, the server's).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportQuality {
    pub pass: bool,
    pub psnr: f64,
    pub ssim: f64,
    /// When the check ran (RFC 3339).
    pub at: String,
    /// A failure's guidance (stored `guidance`; #771: `guidance` is a list elsewhere).
    #[serde(default)]
    pub quality_guidance: Option<Guidance>,
}

/// An encoder that encoded the probe's test clip (`EncoderCaps`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EncoderCaps {
    pub backend: String,
    pub class: VendorClass,
    pub codec: VideoCodec,
    pub hw: bool,
    pub intra_only: bool,
    #[serde(default)]
    pub intra_fps: Option<u32>,
    #[serde(default)]
    pub session_limit: Option<u32>,
    #[serde(default)]
    pub adapter: Option<AdapterId>,
    /// A hardware encoder's quality environment (#285): the worker's digest of its adapter's
    /// driver and the OS build; absent for software encoders.
    #[serde(default)]
    pub env_id: Option<String>,
    #[serde(default)]
    pub export_quality: Option<ExportQuality>,
}
