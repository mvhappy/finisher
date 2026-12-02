//! `media.capabilities` v2 (plan 6B-1 Tasks 2 and 8): the report of the capability probe
//! (`fin-codecs`' `probe`), answered by kind `media.capabilities` v2. 6A's v1 answer and its
//! `Legacy*` types are gone (Task 8); no v1 consumer exists outside this repository.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{ExportQuality, GpuAdapter};
use crate::backend::VendorClass;
pub use crate::backend_audio::AudioProfile;
use crate::format::{AudioCodec, Chroma, VideoCodec};

/// `media.capabilities` takes no params (v1 and v2 alike).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapabilitiesParams {}

/// How a codec direction is served (v2): in hardware, in software, not at all, or not known
/// yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CapLevel {
    Hw,
    Sw,
    None,
    /// Nothing confirmed, but only because the probe ran out of time (#1018): a backend's test
    /// clip or fixture missed its deadline twice, which a busy machine can cause. Not evidence
    /// of no capability: the answer is `provisional`, and the codec is asked about again.
    Unknown,
}

impl CapLevel {
    /// Whether the probe confirmed a backend for the direction (`hw` or `sw`); `none` and
    /// `unknown` are not.
    pub fn available(self) -> bool {
        matches!(self, CapLevel::Hw | CapLevel::Sw)
    }
}

/// A codec profile a capability row is about (absent: the codec as a whole).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Profile {
    /// H.264 Constrained Baseline / Baseline.
    Baseline,
    /// H.264 Main, HEVC Main, AV1 Main.
    Main,
    /// H.264 High, AV1 High.
    High,
    /// HEVC Main 10.
    Main10,
    /// VP9 profile 0 (8-bit 4:2:0).
    Profile0,
    /// VP9 profile 2 (10/12-bit 4:2:0).
    Profile2,
    /// H.264 High 10 (10-bit 4:2:0; cameras, rarely in hardware).
    High10,
    /// H.264 High 4:2:2 (10-bit 4:2:2 cameras).
    High422,
    /// HEVC Main 4:2:2 10 (range extensions; cameras).
    Main422_10,
    /// ProRes 422 (Proxy, LT, standard, HQ).
    ProRes422,
    /// ProRes 4444 and 4444 XQ.
    ProRes4444,
    /// A profile with no row of its own: never served by a backend that claims only named
    /// profiles (`CODEC_UNAVAILABLE`, `codecPlugin` guidance).
    Other,
}

impl Profile {
    /// The profile a stream's sample entry and record name: `profile` is the record's number
    /// (H.264 `profile_idc`, HEVC `general_profile_idc`, AV1 `seq_profile`, the VP9 profile),
    /// `fourcc` the sample entry type (ProRes has no record). `None` when the stream names
    /// none (no record); a number with no row of its own is [`Profile::Other`].
    pub fn of(
        codec: VideoCodec,
        fourcc: [u8; 4],
        profile: Option<u8>,
        bit_depth: u8,
        chroma: Chroma,
    ) -> Option<Profile> {
        if codec == VideoCodec::ProRes {
            return Some(match &fourcc {
                b"ap4h" | b"ap4x" => Profile::ProRes4444,
                _ => Profile::ProRes422,
            });
        }
        let p = profile?;
        Some(match (codec, p) {
            (VideoCodec::H264, 66) => Profile::Baseline,
            (VideoCodec::H264, 77) => Profile::Main,
            (VideoCodec::H264, 100) => Profile::High,
            (VideoCodec::H264, 110) => Profile::High10,
            (VideoCodec::H264, 122) => Profile::High422,
            (VideoCodec::Hevc, 1) => Profile::Main,
            (VideoCodec::Hevc, 2) => Profile::Main10,
            // Range extensions: only 4:2:2 at 10 bits or less has a row.
            (VideoCodec::Hevc, 4) if chroma == Chroma::Yuv422 && bit_depth <= 10 => {
                Profile::Main422_10
            }
            (VideoCodec::Av1, 0) => Profile::Main,
            (VideoCodec::Av1, 1) => Profile::High,
            (VideoCodec::Vp9, 0) => Profile::Profile0,
            (VideoCodec::Vp9, 2) => Profile::Profile2,
            _ => Profile::Other,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    Decode,
    Encode,
}

/// A backend that serves a codec row, by its `fin_media::backend` name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CapBackend {
    pub name: String,
    pub class: VendorClass,
    pub direction: Direction,
    /// Runs on hardware (a hardware MFT, VideoToolbox's hardware decoder).
    pub hw: bool,
}

/// What a gap in the report is about: one closed table (`fin-codecs`' `probe/guidance.rs`
/// holds the text).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum GuidanceCode {
    /// Windows: the HEVC Video Extensions are not installed.
    HevcExtensions,
    /// Windows: the AV1 Video Extension is not installed.
    Av1Extension,
    /// Windows N: the Media Feature Pack is not installed.
    MediaFeaturePack,
    /// Windows LTSC may lack the Store codec extensions.
    LtscStoreCodecs,
    /// A GPU without a hardware decoder or encoder: its driver may be missing or old.
    GpuDriver,
    /// The codec plugin adds it (spec §6.5).
    CodecPlugin,
    /// A later batch of sub-project 6 adds it (`batch`).
    LaterBatch,
}

/// The sub-project 6 batch that closes a `laterBatch` gap. (6B-2 closed its gaps: Linux VP9 is
/// libvpx, H.264 and HEVC take the codec plugin; the journal's `GuidanceBatch` keeps `6B-2`
/// for entries already written.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Batch {
    #[serde(rename = "6C")]
    B6c,
    #[serde(rename = "6D")]
    B6d,
    #[serde(rename = "6E")]
    B6e,
    #[serde(rename = "6F")]
    B6f,
    #[serde(rename = "6G")]
    B6g,
}

/// One line of guidance for a gap: what to do about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Guidance {
    pub code: GuidanceCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Batch")]
    pub batch: Option<Batch>,
    /// The direction the gap is about (absent: both), so a refusal of one direction passes on
    /// its own lines only (6E: an export's encode refusal never shows a decode gap).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Direction")]
    pub direction: Option<Direction>,
    pub fix: String,
}

impl Guidance {
    /// Whether the line applies to `direction` (a line about both applies to each).
    pub fn about(&self, direction: Direction) -> bool {
        self.direction.is_none_or(|d| d == direction)
    }
}

/// One codec (and profile and bit depth, when the row is about one) on this machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CodecCaps {
    pub codec: VideoCodec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Profile")]
    pub profile: Option<Profile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "u8")]
    pub bit_depth: Option<u8>,
    pub decode: CapLevel,
    pub encode: CapLevel,
    /// The backends that would serve it, decode first, in the order they are tried.
    pub backends: Vec<CapBackend>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guidance: Vec<Guidance>,
}

/// A GPU by numeric ids only (owner decision 7): never a name or driver string. This is the
/// wire and journal form; binding a session to an adapter (Windows' LUID, plan 6B-1 Task 6)
/// is `fin-codecs`' own, never serialised, so no per-boot id reaches a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdapterId {
    /// The PCI vendor id.
    pub vendor_id: u32,
    /// The PCI device id.
    pub device_id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "u32")]
    pub driver_major: Option<u32>,
}

/// An encoder that encoded the capability probe's test clip (plan 6B-1 Decision 19).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EncoderCaps {
    pub backend: String,
    pub class: VendorClass,
    pub codec: VideoCodec,
    /// Runs on hardware (VideoToolbox, a hardware MFT, Microsoft's own hardware MFT); the
    /// `hwenc` pool and the proxy kind's resources key on it (Tasks 9, 14).
    pub hw: bool,
    /// Can encode every frame as a keyframe.
    pub intra_only: bool,
    /// Intra-only frames per second at 540p, measured on the test clip (Decision 8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "u32")]
    pub intra_fps: Option<u32>,
    /// Concurrent sessions that opened, up to 4; absent when not counted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "u32")]
    pub session_limit: Option<u32>,
    // The GPU a hardware encoder is bound to (a doc comment here would make the generator
    // copy `AdapterId`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "AdapterId")]
    pub adapter: Option<AdapterId>,
    /// A hardware encoder's quality environment (#285): the worker's `env_id` digest of its
    /// adapter's full driver version and the OS build, which `finisherd` keys its quality
    /// results by. Absent for software encoders, and when the worker could not read them (the
    /// encoder is then never qualified: exports use software).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub env_id: Option<String>,
    // A hardware encoder's result of this machine's current quality check (6E Task 30): filled
    // by `finisherd` from its server data, never by the worker; absent until it ran (a doc
    // comment here would make the generator copy `ExportQuality`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "ExportQuality")]
    pub export_quality: Option<ExportQuality>,
}

/// The OS confinement the worker applied to itself (spec §3.5.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkerSandbox {
    #[default]
    None,
    /// 7C's Linux Landlock `worker` profile (6B-1 Task 18).
    Landlock,
    /// 7C's full `worker` profile on every OS (6G).
    Worker,
}

/// The worker binary's versions and confinement (v2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkerInfo {
    /// The `fin-workers` crate's version.
    pub version: String,
    /// [`RENDER_VERSION`](crate::RENDER_VERSION): part of every cache key (spec §2.5).
    pub render_version: u32,
    pub sandbox: WorkerSandbox,
    /// The compositor's pipeline set (`fin_compositor::shader_digest`: its WGSL and pipeline
    /// code, 16 hex digits): part of the GPU shader cache's key (sp6 §26.7 answer 8). An answer
    /// from before it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub shader_digest: Option<String>,
    /// The worker's [`QUALITY_CHECK_VERSION`](super::QUALITY_CHECK_VERSION) (6E Task 30): a kept
    /// result of another version is stale. An answer from before it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "u32")]
    pub quality_check: Option<u32>,
}

/// One audio codec (and profile, when the row is about one: HE-AAC) on this machine: the
/// build's audio backends (6C) that serve it, with guidance for a gap (6C Tasks 15–17).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AudioCodecCaps {
    pub codec: AudioCodec,
    /// Absent: the codec as a whole (AAC: AAC-LC).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<AudioProfile>,
    pub decode: CapLevel,
    pub encode: CapLevel,
    pub backends: Vec<CapBackend>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guidance: Vec<Guidance>,
}

/// Why the probe left a hardware encoder out (plan 6B-1 Decision 19).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ExclusionReason {
    /// It did not open.
    OpenFailed,
    /// It opened but failed the test clip (an error, a missing or extra packet, no keyframe
    /// first, no configuration record).
    Failed,
    /// `ENCODER_HUNG`'s deadline passed (Decision 20).
    Hung,
}

/// A hardware encoder the probe found but left out: it failed its test clip, so neither the
/// proxy codec choice nor `hwenc` counts it. Names and the error's code only (owner decision
/// 7: no OS string).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExcludedEncoder {
    pub backend: String,
    pub class: VendorClass,
    pub codec: VideoCodec,
    pub reason: ExclusionReason,
    /// The error's code (`ENCODE_FAILED`, `ENCODER_HUNG`, `CODEC_UNAVAILABLE`, …).
    pub code: String,
}

/// A platform decoder the probe dropped from every row of a codec: its one-frame fixture did
/// not decode (`failed`: it did not open, erred or gave no frame) or passed the decode deadline
/// (`hung`). Names only (owner decision 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DroppedDecoder {
    pub backend: String,
    pub class: VendorClass,
    pub codec: VideoCodec,
    /// `failed` or `hung` (a decoder that did not open is `failed`).
    pub reason: ExclusionReason,
}

/// What `media.capabilities` v2 answers: per codec, profile and bit depth what this machine
/// decodes and encodes and through which backend (with guidance for every gap), the audio
/// codecs, the encoders that passed their test clip (and those left out), the decoders the
/// probe dropped, whether a timeout made the answer provisional, the GPU a render would use and
/// the worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MediaCapabilities {
    pub codecs: Vec<CodecCaps>,
    pub audio: Vec<AudioCodecCaps>,
    pub encoders: Vec<EncoderCaps>,
    /// Hardware encoders that failed their test clip (absent when none did).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded: Vec<ExcludedEncoder>,
    /// Platform decoders whose fixture failed or timed out (absent when none did).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dropped: Vec<DroppedDecoder>,
    /// A timeout left something out (an encoder's clip or intra-only clip hung, a decoder's
    /// fixture passed its deadline): perhaps the machine's load, so `finisherd` asks again
    /// later. Absent when the answer is final.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub provisional: bool,
    pub gpu: Option<GpuAdapter>,
    pub worker: WorkerInfo,
}

impl MediaCapabilities {
    /// The rows of `codec` (every profile and depth).
    pub fn rows(&self, codec: VideoCodec) -> impl Iterator<Item = &CodecCaps> {
        self.codecs.iter().filter(move |c| c.codec == codec)
    }

    /// The backends a job planned from this answer must not open: the dropped decoders and the
    /// excluded encoders (`finisherd` builds the same from the wire form: `avoidOf`).
    pub fn avoid(&self) -> BackendAvoid {
        let to = |backend: &str, codec| BackendRef {
            backend: backend.to_string(),
            codec,
        };
        BackendAvoid {
            decoders: (self.dropped.iter())
                .map(|d| to(&d.backend, d.codec))
                .collect(),
            encoders: (self.excluded.iter())
                .map(|x| to(&x.backend, x.codec))
                .collect(),
        }
    }
}

/// A backend, by its `fin_media::backend` name, for one codec.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackendRef {
    pub backend: String,
    pub codec: VideoCodec,
}

/// The backends a media job must not open (6B-1 Task 8 review round 2): what the capability
/// report the host planned with left out (its `dropped` decoders and `excluded` encoders). The
/// kinds' `prepare` hands it to the worker as `start.job.extra.avoid`; the worker opens
/// decoders and encoders from the rest without probing again (a cold worker's probe costs about
/// 0.5 s and, under load, could answer otherwise). Absent or empty: the worker's full set (no
/// report yet).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackendAvoid {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decoders: Vec<BackendRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub encoders: Vec<BackendRef>,
}

impl BackendAvoid {
    pub fn is_empty(&self) -> bool {
        self.decoders.is_empty() && self.encoders.is_empty()
    }

    /// Whether the decoder `backend` is left out for `codec`.
    pub fn decoder(&self, backend: &str, codec: VideoCodec) -> bool {
        (self.decoders.iter()).any(|r| r.backend == backend && r.codec == codec)
    }

    /// Whether the encoder `backend` is left out for `codec`.
    pub fn encoder(&self, backend: &str, codec: VideoCodec) -> bool {
        (self.encoders.iter()).any(|r| r.backend == backend && r.codec == codec)
    }
}
