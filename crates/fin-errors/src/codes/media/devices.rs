//! The details of the media feature's GPU, encoder, decoder and audio codes (#323 Task 4c).
//!
//! Relays every media worker's error goes through, declared on the codes they reach:
//! - `fin-workers`' `job_error` copies an error's `fix` into `details.fix` (only `media.proxy`'s
//!   `outcomeOf` lifts it back out), so a code raised with a fix in a worker carries `fix`.
//! - An export draws what a decoder or picture source refused as a refusal of its frame
//!   (`render_video.rs` `refusal`): the skip's own details, the decoder's `asset` and `message`
//!   (`sources.rs` `decode_issue`, `open_cache.rs`, `images.rs` `issue`), then `at`, `frame` and
//!   `items` (every refusing skip of the frame, [`SkipOfFrame`]). What an export draws with a
//!   warning gains the skip's `item` and its time `at` instead.
//! - `finisherd`'s capability re-probe (`media/frames.ts` `capabilityReprobe`) adds the `job`
//!   that failed.
//!
//! Times (`at`, `time`, `speed`) are rationals, sent as text.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::SkipOfFrame;
use crate::Details;

/// `GPU_UNAVAILABLE`: no GPU to draw or decode on. `reason`: the compositor's (`fin-compositor`)
/// `noAdapter` / `noSoftwareAdapter` (with the `FIN_GPU` `choice`; the browser's `Gpu::open_web`
/// sends `choice: webgpu`, and `noDevice` from it is never `pinned`), `unknownChoice`
/// and `badAdapterPin` (the `env` variable and its `value`: `FIN_GPU`; `FIN_GPU_ADAPTER` or D3D11VA's `FIN_D3D11VA_ADAPTER`),
/// `pinOutsideChoice` (`wanted`), `adapterMissing` (`wanted`, the last enumeration's pins
/// `seen`, `attempts`; D3D11VA's names its `backend`), `noDevice` (`choice`, `pinned`); a
/// hardware decoder's `deviceRemoved` (`backend`; D3D11VA's failed `call` and its `hr`) or
/// `stalled` (`backend`, `stalledMs`); a frame feed's `adapterChanged` (the `expected` GPU and
/// the worker's `actual` one); `finisherd`'s `noAdapter` and `driverUnknown` for a frame feed.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct GpuUnavailable {
    pub reason: String,
    /// The `FIN_GPU` choice, as the compositor spells it (`Auto`, `Software`, `Backend(…)`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<String>,
    /// The environment variable a refused setting came from (`unknownChoice`: `FIN_GPU`;
    /// `badAdapterPin`: `FIN_GPU_ADAPTER` or `FIN_D3D11VA_ADAPTER`), and its `value`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// The adapter that gave no device is the one `FIN_GPU_ADAPTER` names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    /// The pin (`<backend>:<vendor hex>:<device hex>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wanted: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempts: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<String>,
    /// The `HRESULT`, as `0x…` hex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hr: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stalled_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<FeedGpuId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual: Option<FeedGpuId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<SkipOfFrame>>,
}

impl Details for GpuUnavailable {
    const CODE: &'static str = "GPU_UNAVAILABLE";
}

/// A frame feed's GPU identity (`fin-media`'s `FeedGpu`): never a driver string, only its
/// digest `driverId` (16 lower-case hex digits).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FeedGpuId {
    pub backend: String,
    pub name: String,
    pub vendor: u64,
    pub device: u64,
    pub software: bool,
    pub driver_id: String,
}

/// `GPU_DEVICE_LOST`: the compositor's device was lost (wgpu's `reason`), retried once on a
/// fresh worker. A test job's (`test.fail`) has no details.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct GpuDeviceLost {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for GpuDeviceLost {
    const CODE: &'static str = "GPU_DEVICE_LOST";
}

/// `GPU_OUT_OF_MEMORY`: a GPU allocation failed (wgpu's `error` text), retried with backoff.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct GpuOutOfMemory {
    pub error: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for GpuOutOfMemory {
    const CODE: &'static str = "GPU_OUT_OF_MEMORY";
}

/// `ENCODER_HUNG` (`fin-codecs` `hung.rs`): the `backend` that stopped producing output twice
/// in one job, or with no other encoder left, and its `adapter` (`null` for a software
/// encoder or none bound).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct EncoderHung {
    pub backend: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter: Option<CodecAdapter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
}

impl Details for EncoderHung {
    const CODE: &'static str = "ENCODER_HUNG";
}

/// `DECODER_HUNG` (`fin-codecs` `session_decode.rs`): the hardware `backend` that stopped
/// answering twice, or with no fallback left, and its `adapter` (`null` when none is known).
/// An export's refusal adds the module's frame keys.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DecoderHung {
    pub backend: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter: Option<CodecAdapter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<SkipOfFrame>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
}

impl Details for DecoderHung {
    const CODE: &'static str = "DECODER_HUNG";
}

/// A GPU by numeric ids only (`fin-media`'s `AdapterId`): never a name or a driver string.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CodecAdapter {
    pub vendor_id: u64,
    pub device_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver_major: Option<u64>,
}

/// `DECODE_FAILED`: a video or audio decoder failed (`fin-codecs`), or the encoder quality
/// check could not read its stream back. Each backend names its own facts: the `backend`; the
/// packet (`frame`, `packet`) and the OS's or library's status (`hresult`, Media Foundation's;
/// `status`, Apple's and libopus's; `error`, dav1d's and libvpx's with its `name` and `detail`;
/// `hr` and the failed `call`, D3D11VA's); `reason` (`pixelFormat` with the buffer's `format`,
/// `maxPixels` / `size` with `pixels`, `width`, `height`, `maxPixels`, `bufferBytes`,
/// `missingReference` with its `slot`, `afterCorrupt`, `asyncMft`, `bufferTooSmall` with the
/// `buffer`'s `bytes` and `size`, `bitstream`, `panic`, or libopus's error text); a surface's
/// (`surface`, `count`, `asked`, `got`, `pitch`, `rows`, `bytes`); an audio decoder's `codec`,
/// `direction`, `during`, `channels` and `rate`. D3D11VA's guards add the texture array's
/// (`count`, `max`, `arrayWidth`, `arrayHeight`) and its decoder configs' (`config`, `configs`),
/// the staging texture's (`staging`, `extent`, `lumaRows`, `chromaRows`, `row`) and a VP9
/// frame's `headers`; the browser preview its `tier`, `index` and `where: client`. Some sites
/// send no details. An export's refusal, and an export's audio mix (`asset`), add the module's
/// frame keys.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DecodeFailed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codec: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub during: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packet: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hresult: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hr: Option<String>,
    /// A fourcc.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixels: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_pixels: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buffer_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buffer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub got: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channels: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate: Option<u64>,
    /// D3D11VA's texture-array guards: the most slices a texture array has (`max`), the coded size the array holds (`arrayWidth`, `arrayHeight`; `width` and `height` are the picture's), and a decoder config's index (`config`) past the `configs` the device listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub array_width: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub array_height: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configs: Option<u64>,
    /// The staging texture's state (`Empty`, `Copying(n)`, `Copied(n)`), when a read of a surface found no completed copy of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staging: Option<String>,
    /// A mapped staging texture's bytes (`extent`: what its layout needs; `bytes`: what it holds), and its rows: `lumaRows` and `chromaRows` held, each `row` bytes long (the first luma row's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extent: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub luma_rows: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chroma_rows: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<u64>,
    /// A VP9 frame's headers' declared bytes, past the frame's own `bytes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<u64>,
    /// The browser preview's (`where: client`): the proxy's `tier` and the frame's `index`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#where: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<SkipOfFrame>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for DecodeFailed {
    const CODE: &'static str = "DECODE_FAILED";
}

/// `UNSUPPORTED_PIXEL_FORMAT`: a picture no compositor reads (its `format` and why, `reason`;
/// a caption quad's index `quad`), a JPEG coding or `colourSpace` (CMYK, YCCK) the image
/// decoder refuses, or a dav1d picture `layout` and `bitDepth` (with its `backend`). An
/// export's refusal adds the module's frame keys.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UnsupportedPixelFormat {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour_space: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quad: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bit_depth: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<SkipOfFrame>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
}

impl Details for UnsupportedPixelFormat {
    const CODE: &'static str = "UNSUPPORTED_PIXEL_FORMAT";
}

/// `COLOUR_PROFILE_UNSUPPORTED` (a warning, `fin-graphics`): an image whose colour profile is
/// neither sRGB nor Display P3, drawn as sRGB: why (`reason`), the image `format`, and a PNG's
/// colour `chunk`. Drawn in an export, it gains the decode's `message`, the layer `item` and
/// the time `at`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ColourProfileUnsupported {
    pub reason: String,
    pub format: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chunk: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// An export preflight's layer verdicts of this code (`export/preflight/items.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<super::ExportSkipRow>>,
}

impl Details for ColourProfileUnsupported {
    const CODE: &'static str = "COLOUR_PROFILE_UNSUPPORTED";
}

/// `AUDIO_NON_FINITE` (an export's warning, RENDER-8): `asset` answered `samples` NaN or
/// infinite samples, mixed as silence.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AudioNonFinite {
    pub asset: String,
    pub samples: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for AudioNonFinite {
    const CODE: &'static str = "AUDIO_NON_FINITE";
}

/// `AUDIO_STRETCH_EXTREME` (an export's warning): `item` plays at `speed`, outside the 1/4 to
/// 4 the time stretch does well.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AudioStretchExtreme {
    pub item: String,
    pub speed: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for AudioStretchExtreme {
    const CODE: &'static str = "AUDIO_STRETCH_EXTREME";
}

/// `SOURCE_OUT_OF_RANGE` (an export's warning, spec §10.2): `item`'s source `time` fell outside
/// its original's frames at the timeline's `at`, so its first or last frame was drawn.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SourceOutOfRange {
    pub item: String,
    pub time: String,
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// An export preflight's layer verdicts of this code (`export/preflight/items.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<super::ExportSkipRow>>,
}

impl Details for SourceOutOfRange {
    const CODE: &'static str = "SOURCE_OUT_OF_RANGE";
}
