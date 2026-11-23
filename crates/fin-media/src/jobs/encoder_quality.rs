//! `media.encoderQuality` v1 (6E Task 30, OD4): the per-machine quality check of each hardware
//! video encoder the capability answer lists (class `gpu`, or `os` with `hw: true`), by 6B-1's
//! T5 method. The worker encodes [`CHECK_FRAMES`] frames of the frame-id pattern with motion at
//! 1080p30 (VBR 8 Mb/s, a closed 1 s GOP, no B-frames) through `open_encoder` with
//! `EncodePurpose::Qualify`, decodes them with this machine's decoder for the codec and answers a
//! [`EncoderCheck`] per encoder. It **passes** when every frame has PSNR ≥ [`PSNR_FLOOR`] dB and
//! SSIM ≥ [`SSIM_FLOOR`] (T5's export floor), the frame count and ids are exact, keyframes are
//! where asked and the stream is within the export cap ([`size_cap`]).
//!
//! `finisherd` keeps the results in its server data only (`media/encoder-quality.json`), keyed by
//! the encoder, the adapter, the row's `envId` ([`env_id`]: the encoder adapter's full driver
//! version and the OS build, digested by the worker, #285) and [`QUALITY_CHECK_VERSION`]; the
//! capability answer it serves carries each encoder's [`ExportQuality`]. The export chooser
//! (Task 31) takes a hardware encoder only with a passing one, and the worker opens it only
//! while its own `envId` is still the plan's.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::caps::{AdapterId, BackendRef, Guidance};
use crate::backend::VendorClass;
use crate::format::VideoCodec;

/// The check's version: a result made by another is stale (it runs again). Bump it with any
/// change to what is encoded, how it is measured or the floors. 2 (6E Batch J review): a
/// verdict needs the session's own hardware report and the adapter the check ran on, so v1
/// verdicts, made without either, are stale. 3 (#285): a verdict is kept under the row's `envId`
/// (the driver build and the OS update revision), which v2 checks did not record.
pub const QUALITY_CHECK_VERSION: u32 = 3;
/// Frames encoded (2 s at 30 fps).
pub const CHECK_FRAMES: u32 = 60;
/// The check's picture and rate.
pub const CHECK_WIDTH: u32 = 1920;
pub const CHECK_HEIGHT: u32 = 1080;
pub const CHECK_FPS: u32 = 30;
/// VBR target.
pub const CHECK_BPS: u32 = 8_000_000;
/// A keyframe every second (closed GOPs).
pub const CHECK_KEY_EVERY: u32 = 30;
/// T5's export floor (6B-1 T5; OD4).
pub const PSNR_FLOOR: f64 = 38.0;
pub const SSIM_FLOOR: f64 = 0.97;
/// A PSNR above this is reported as this (an identical frame's is infinite, which JSON lacks).
pub const PSNR_CAP: f64 = 100.0;

/// The environment a hardware encoder's check speaks for (#285): 16 hex digits of the BLAKE3
/// digest of a domain tag, the encoder adapter's full user-mode driver version (`None` where the
/// OS build covers the driver: VideoToolbox) and the OS build (Windows' build and update
/// revision), each part length-prefixed. A digest only, never the strings (owner decision 7):
/// `fin_codecs::quality_env` reads them on the worker.
pub fn env_id(driver: Option<&str>, os_build: &str) -> String {
    let mut h = blake3::Hasher::new();
    h.update(b"fin encoder quality env v1\0");
    let mut part = |bytes: &[u8]| {
        h.update(&(bytes.len() as u64).to_le_bytes());
        h.update(bytes);
    };
    match driver {
        None => part(b"-"),
        Some(d) => {
            part(b"+");
            part(d.as_bytes());
        }
    }
    part(os_build.as_bytes());
    h.finalize().to_hex()[..16].to_string()
}

/// A 64-bit user-mode driver version (DXGI's `CheckInterfaceSupport`) as Windows writes it: four
/// 16-bit parts, high first (`32.0.32015.7029`).
pub fn umd_version(v: u64) -> String {
    let p = |shift: u32| (v >> shift) & 0xffff;
    format!("{}.{}.{}.{}", p(48), p(32), p(16), p(0))
}

/// The stream's largest size: twice the target bitrate over the clip's duration, the export's
/// own cap on a VBR overshoot (a 2 s clip at 8 Mb/s: 4 MB).
pub fn size_cap(bps: u32, frames: u32, fps: u32) -> u64 {
    2 * u64::from(bps) / 8 * u64::from(frames) / u64::from(fps.max(1))
}

/// `media.encoderQuality` params: the encoders to check (`backend`, `codec`); empty checks every
/// hardware video encoder the worker's own probe lists.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EncoderQualityParams {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub encoders: Vec<BackendRef>,
}

/// The worst frame's measures (PSNR in dB, capped at [`PSNR_CAP`]; SSIM of luma).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QualityWorst {
    pub psnr: f64,
    pub ssim: f64,
}

/// Finite (capped, never NaN): equality is total (the export report is `Eq`).
impl Eq for QualityWorst {}

/// Why a check failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum QualifyFailure {
    /// A frame's PSNR is below [`PSNR_FLOOR`].
    Psnr,
    /// A frame's SSIM is below [`SSIM_FLOOR`].
    Ssim,
    /// More or fewer frames came back than went in.
    FrameCount,
    /// A frame came back with another id, none, or another size.
    FrameId,
    /// A keyframe missing where asked, or one where not asked.
    Keyframes,
    /// The stream is over [`size_cap`].
    Size,
    /// The encoder did not open, failed or hung (`code` says which). Not a verdict.
    Encode,
    /// This machine's decoder could not read the stream back (`code`). Not a verdict.
    Decode,
}

impl QualifyFailure {
    /// Whether the check judged the encoder's output (PSNR, SSIM, frames, keyframes, size), so
    /// `finisherd` keeps the failure until the key changes. An encode, open, hang or decode
    /// error judged nothing: no result is kept and the encoder is checked again at the next
    /// capability answer (a passing check never carries a failure).
    pub fn verdict(self) -> bool {
        !matches!(self, QualifyFailure::Encode | QualifyFailure::Decode)
    }
}

/// One encoder's check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EncoderCheck {
    pub backend: String,
    pub class: VendorClass,
    pub codec: VideoCodec,
    // The GPU the encoder is bound to (a doc comment here would make the generator copy it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "AdapterId")]
    pub adapter: Option<AdapterId>,
    /// The environment the check ran under: the worker's [`env_id`] for the encoder's adapter
    /// (absent when it could not be read). `finisherd` keeps a verdict only when it is the row's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub env_id: Option<String>,
    pub pass: bool,
    /// Absent when no frame came back to measure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "QualityWorst")]
    pub worst: Option<QualityWorst>,
    /// Frames encoded a second (encode only).
    pub fps: u32,
    /// Frames that came back.
    pub frames: u32,
    /// Stream bytes.
    pub bytes: u64,
    // Why it failed (absent when it passed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "QualifyFailure")]
    pub failure: Option<QualifyFailure>,
    /// The error code of an `encode` or `decode` failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub code: Option<String>,
    /// The first frame at fault, when one is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "u32")]
    pub frame: Option<u32>,
}

/// What `media.encoderQuality` answers: one check per encoder, made by `checkVersion`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EncoderQualityResult {
    pub check_version: u32,
    pub checks: Vec<EncoderCheck>,
}

/// An encoder row's export quality in the capability answer `finisherd` serves (filled from its
/// server data, never by the worker): whether it passed this machine's current check, its worst
/// frame and when it ran (RFC 3339). A failure carries `gpuDriver` guidance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExportQuality {
    pub pass: bool,
    pub psnr: f64,
    pub ssim: f64,
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Guidance")]
    pub guidance: Option<Guidance>,
}

/// The capability answer is `Eq`; the measures are finite (capped, never NaN), so equality is
/// total here.
impl Eq for ExportQuality {}

/// The GPU a qualified encoder's check ran on, by PCI ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QualifiedAdapter {
    pub vendor_id: u32,
    pub device_id: u32,
}

/// A hardware encoder the export chooser took because it passed this machine's check (6E
/// Task 31): what the host planned with, which the worker holds against its own facts before it
/// opens the encoder (the check's version, the adapter and the `envId` digest, recomputed live:
/// a driver or OS update since the check is a mismatch), and the measures the report names.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QualifiedEncoder {
    pub backend: String,
    pub codec: VideoCodec,
    pub check_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "QualifiedAdapter")]
    pub adapter: Option<QualifiedAdapter>,
    /// The row's [`env_id`] the check was kept under (absent from an older plan: never opened).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub env_id: Option<String>,
    pub psnr: f64,
    pub ssim: f64,
}

/// Finite measures (from the check): equality is total.
impl Eq for QualifiedEncoder {}
