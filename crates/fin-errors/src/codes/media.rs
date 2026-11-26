//! The media feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details `Open` until typed (errors plan Task 4).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Class::*;
use crate::{Details, Entry};

const F: &str = "media";

pub const CODES: &[Entry] = &[
    Entry::open(F, "UNSUPPORTED_CONTAINER", Validation),
    // A media file `fin-container` refuses (sub-project 6 spec §17), beside
    // UNSUPPORTED_CONTAINER: what the file is, not how the request was made.
    Entry::open(F, "UNSUPPORTED_TRANSFORM", Validation),
    Entry::open(F, "MEDIA_CORRUPT", Validation),
    Entry::open(F, "MEDIA_LIMIT", Validation),
    // An SVG the sanitiser refuses, or whose `media.svgCheck` crashed, hung or ran out of
    // memory (6D Decision 13), at `asset.probe`.
    Entry::open(F, "SVG_UNSAFE", Validation),
    Entry::open(F, "SVG_INVALID", Validation),
    // A Lottie template whose `media.templateCheck` failed: thorvg refused it, or it crashed,
    // hung or ran out of memory (6D Decisions 17 and 27), at `asset.probe` and at commit.
    Entry::open(F, "TEMPLATE_INVALID", Validation),
    // An asset's content changed between a request and the job that serves it (6B-1 Task 11:
    // `media.probeDeep`'s fingerprint check).
    Entry::open(F, "ASSET_CHANGED", Validation),
    // Arch D40: an asset whose root has no folder here, and one with no whole-file hash yet.
    Entry::typed::<AssetRootUnmapped>(F, Validation),
    Entry::typed::<AssetHashMissing>(F, Validation),
    // A look's or export's destination is not writable or lies inside `.finisher/` or
    // `assets/` (spec §17): the request names it.
    Entry::open(F, "EXPORT_DESTINATION", Validation),
    // What an export refuses (6E Task 14, Decision 9): an original missing, a layer, a caption,
    // a matte, a LUT, a template it cannot draw (`TEMPLATE_INVALID`, above), a rev the store can no longer read, a format
    // template that does not parse, an audio effect the mixer does not know.
    Entry::open(F, "ORIGINALS_MISSING", Validation),
    Entry::open(F, "CAPTIONS_UNMEASURED", Validation),
    Entry::open(F, "MATTE_MISSING", Validation),
    Entry::open(F, "LUT_INVALID", Validation),
    Entry::open(F, "LAYER_UNAVAILABLE", Validation),
    Entry::open(F, "REV_UNAVAILABLE", Validation),
    Entry::open(F, "FORMAT_TEMPLATE_INVALID", Validation),
    Entry::open(F, "AUDIO_EFFECT_UNAVAILABLE", Validation),
    // No container-parse permit freed within its wait (audit-p review S3): other probes hold
    // them, or a stalled volume does; retry (`details.permits`, `waitedMs`, `stalled`, `path`).
    // Also finisherd's limiter for originals (#218): a call on a stalled volume, or under a mount
    // where one is stuck (`reason: "stalled"`, `path`, `mount`), or no place in its budget in time
    // (`reason: "busy"`, `waitedMs`, `budget`).
    Entry::open(F, "MEDIA_BUSY", Unavailable),
    // The compositor's GPU (sub-project 6 spec §17): no adapter, not even a software one; the
    // device was lost; an allocation failed. 5C retries the last two on a fresh worker.
    Entry::open(F, "GPU_UNAVAILABLE", Unavailable),
    Entry::open(F, "GPU_DEVICE_LOST", Unavailable),
    Entry::open(F, "GPU_OUT_OF_MEMORY", Unavailable),
    // No decoder for an asset's codec, profile or bit depth on this machine (spec §17;
    // `fin asset reprobe --deep`, 6B-1 Task 11): `details.codec`, `failure`.
    Entry::open(F, "CODEC_UNAVAILABLE", Unavailable),
    // An encoder stopped producing output twice in one job, or with no other encoder left
    // (6B-1 plan Decision 20): `details.backend`, `details.adapter` (numeric ids or null).
    Entry::open(F, "ENCODER_HUNG", Unavailable),
    // A hardware decoder (D3D11VA) stopped answering twice in one job, or with no other decoder
    // left (6B-2 plan Decision 9): `details.backend`, `details.adapter`. A removed device is
    // `GPU_UNAVAILABLE {reason: deviceRemoved}` from the decoder, which its session handles as
    // a hang.
    Entry::open(F, "DECODER_HUNG", Unavailable),
    // The media cache could not take or keep an entry (6B-1 plan Decision 12): its volume is
    // full (`details.reason: full`, `freeBytes`, `neededBytes`; the job fails without a retry),
    // or its directory or index failed (`reason: io | index`).
    Entry::open(F, "CACHE_IO", Unavailable),
    // The proxy a consumer needs is being made (6B-1 Task 14): `details.asset`, `tier`, `job`.
    Entry::open(F, "PROXY_UNAVAILABLE", Unavailable),
    // A job's mapped file failed `fin-shm`'s checks (a link, a hard link, a special file, a
    // size against its ring header or cap, a truncation while read; sub-project 6 spec §17):
    // the job failed, not the request.
    Entry::open(F, "SHM_REFUSED", Unavailable),
    // An SVG's `media.svgCheck` could not run (6D Task 14: no media worker, the queue full,
    // cancelled, a staging failure), at `asset.probe`: `details.reason`; retry later.
    Entry::open(F, "SVG_UNCHECKED", Unavailable),
    // A Lottie template's `media.templateCheck` could not run (6D Decision 27: no media worker,
    // the queue full, cancelled, the wait out), at `asset.probe` or at commit: retry later.
    Entry::open(F, "TEMPLATE_UNCHECKED", Unavailable),
    // 6E Task 14: no encoder here serves an export's template (fix: the codec plugin, or
    // `av1-web`), and an export's encode or verification failed.
    Entry::open(F, "EXPORT_TEMPLATE_UNSUPPORTED", Unavailable),
    Entry::open(F, "ENCODE_FAILED", Unavailable),
    // No matte producer runs on this server (6D Task 17, `media.matte.encode`): sub-project 8's
    // plugins bring them; a test-hooks build has its own.
    Entry::open(F, "MATTE_PRODUCER_UNAVAILABLE", Unavailable),
    // Text that needs a font no pin of the project provides (Decision 35): an error for an
    // SVG asset, a warning elsewhere. Raised before the catalogue knew it; admitted untyped (#323).
    Entry::open(F, "FONT_UNPINNED", Internal),
    Entry::typed::<FontMissing>(F, Internal),
    // 6F Global Constraints: the browser preview stalled (a notice, never thrown).
    Entry::typed::<PreviewStalled>(F, Unavailable),
    // 6F Global Constraints: the browser lacks what the preview engine needs (`mount` refuses).
    Entry::typed::<PreviewUnsupported>(F, Unavailable),
    // Raised before the catalogue knew them (#100, #669): rows at the class they had, `internal`
    // (exit 6), details `Open`; another class is a listed break (D39).
    Entry::open(F, "AUDIO_NON_FINITE", Internal),
    Entry::open(F, "AUDIO_STRETCH_EXTREME", Internal),
    Entry::open(F, "COLOUR_PROFILE_UNSUPPORTED", Internal),
    Entry::open(F, "DECODE_FAILED", Internal),
    Entry::open(F, "EXPORT_ASPECT_FIT", Internal),
    Entry::open(F, "EXPORT_QUALITY_LOW", Internal),
    Entry::open(F, "LOUDNESS_TARGET_UNREACHABLE", Internal),
    Entry::open(F, "MEDIA_FETCH_FAILED", Internal),
    Entry::open(F, "PREVIEW_SESSION_CLOSED", Internal),
    Entry::open(F, "SOURCE_OUT_OF_RANGE", Internal),
    Entry::open(F, "UNSUPPORTED_PIXEL_FORMAT", Internal),
    Entry::open(F, "WORKER_PROTOCOL", Internal),
];

/// `FONT_MISSING`: a pinned font file that is not on this server, so captions using it are
/// unmeasured (`fin-node` `fonts::status`'s warning, and the server's font URLs' error).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FontMissing {
    /// The face key.
    pub key: String,
    /// The pinned file's SHA-256.
    pub sha256: String,
    /// Why it is missing.
    pub reason: String,
}

impl Details for FontMissing {
    const CODE: &'static str = "FONT_MISSING";
}

/// `ASSET_ROOT_UNMAPPED` (arch D40): an asset location whose root (a library or linked folder,
/// by id) has no folder on this server: offline here until it is mapped or relinked.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssetRootUnmapped {
    /// The asset, when one is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    /// The location's root as the record holds it (`fin_core`'s `AssetRoot`).
    pub root: serde_json::Value,
}

impl Details for AssetRootUnmapped {
    const CODE: &'static str = "ASSET_ROOT_UNMAPPED";
}

/// `ASSET_HASH_MISSING` (arch D40): assets whose whole-file hash is not recorded yet.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssetHashMissing {
    /// The assets without a hash.
    pub assets: Vec<String>,
}

impl Details for AssetHashMissing {
    const CODE: &'static str = "ASSET_HASH_MISSING";
}

/// `PREVIEW_STALLED` (6F Global Constraints, Decision 14): the browser preview's video or audio
/// could not keep up (the audio rings ran dry, more read cursors than span slots, a source still
/// being made or unreadable). A notice the engine raises, never thrown: the scheduler holds video
/// rather than play silence silently.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreviewStalled {
    /// `video` or `audio`.
    pub what: String,
    /// The asset, when one is to blame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    /// How long it stalled, in milliseconds (0 when not measured).
    pub millis: f64,
    /// Why: audio's `underrun`, `cursors`, `making`, `source` or `read`; video's `decoders`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The item that is silent (`cursors`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// The job making the asset's audio (`making`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    /// The code of the failure behind it (`source`, `read`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
}

impl Details for PreviewStalled {
    const CODE: &'static str = "PREVIEW_STALLED";
}

/// `PREVIEW_UNSUPPORTED` (6F Global Constraints, Decision 23): the browser preview engine refuses
/// to mount on a page without every API it needs; the fix names the fallback player
/// (server-rendered scrub frames and the `540` proxy in a `<video>` element).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreviewUnsupported {
    /// What is missing, in this order: `webgpu`, `webcodecs`, `crossOriginIsolated`,
    /// `audioWorklet`, `offscreenCanvas`.
    pub missing: Vec<String>,
}

impl Details for PreviewUnsupported {
    const CODE: &'static str = "PREVIEW_UNSUPPORTED";
}
