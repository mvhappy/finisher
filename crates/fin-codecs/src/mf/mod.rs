//! Media Foundation (Windows 11; plan 6B-1 Tasks 6–7, spec §6.1–6.2, arch §27.3): decoding
//! H.264, HEVC Main/Main10 (with the HEVC Video Extensions), AV1 (with the AV1 Video
//! Extension) and VP9 to NV12 or P010 on the compositor's adapter. HDR stays HDR (P010 with its
//! tags): the compositor's shader tone-maps it (Decision 9; no OS tone mapping here). Encoding
//! H.264 (`encode`): a GPU vendor's hardware MFT on that adapter for proxies, Microsoft's H.264
//! encoder MFT for proxies and exports (the policy decides, Task 7).
//!
//! Backend (Decision 3): **`mf-ms`** (class `os`) is Microsoft's own decoder MFT of a codec —
//! the built-in H.264 decoder or the H.265/VPx ones by CLSID, or a Store video extension
//! published by Microsoft (package family `Microsoft.*_8wekyb3d8bbwe`) — given a D3D11 device
//! on the compositor's adapter when it takes one: hardware decode through DXVA on that GPU.
//! Any other decoder MFT is never used: a codec pack's (an unknown CLSID or package), and a GPU
//! vendor's hardware decoder MFT (`mf-hw`), which is always asynchronous and of which the
//! validation host has none to test the async decode path with (Microsoft's MFT decodes on the
//! same GPU through DXVA). An async decoder MFT is refused when opened.
//!
//! An N edition without the Media Feature Pack has no `mfplat.dll`: nothing links it, so the
//! worker still starts, every Media Foundation backend reports `CODEC_UNAVAILABLE` with
//! `mediaFeaturePack` guidance, and dav1d still decodes AV1.
//!
//! `unsafe` lives only in `sys` (`sys.rs`, `sys/`), which 6C's AAC (`audio/os/mf.rs`) also uses.

mod avc;
mod codecapi;
mod decode;
mod dxva;
mod encode;
mod encode_types;
mod format;
mod replay;
#[allow(unsafe_code)]
pub(crate) mod sys;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use fin_core::CoreError;
use fin_media::backend::BackendEntry;
use fin_media::jobs::{AdapterId, Profile};
use fin_media::{Chroma, VideoCodec};
use serde_json::json;
use windows::Win32::Media::MediaFoundation::{
    CLSID_MSH264DecoderMFT, CLSID_MSH265DecoderMFT, CLSID_MSVPxDecoder,
};

use crate::config::{AdapterBinding, DecoderConfig, StreamDesc};
use crate::probe::guidance::Gap;
use crate::registry::{DecoderBackend, EncoderBackend, ProbeResult, entry};
use crate::traits::VideoDecoder;

pub use dxva::hardware_decode;
pub use encode::MfEncoderBackend;

/// Which MFT a backend uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    /// Microsoft's own (class `os`).
    Ms,
    /// A GPU vendor's hardware MFT on one adapter (class `gpu`): encoders only.
    Hw,
    /// Microsoft's AVC DX12 encoder MFT (`VEN_1414`) on one adapter (class `gpu`, 6B-1 OD2,
    /// 6E Task 33): encoders only.
    Dx12,
}

impl Kind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::Ms => "mf-ms",
            Kind::Hw => "mf-hw",
            Kind::Dx12 => "mf-dx12",
        }
    }
}

/// The PCI vendor id DXGI and the MFT registry give Microsoft (WARP, the DX12 MFTs).
pub(crate) const MICROSOFT: u32 = 0x1414;

/// Microsoft's decoder MFTs by CLSID (a Store video extension's MFT has none: its package
/// activates it).
const MS_DECODERS: [windows::core::GUID; 3] = [
    CLSID_MSH264DecoderMFT,
    CLSID_MSH265DecoderMFT,
    CLSID_MSVPxDecoder,
];

/// Microsoft's Store publisher id: the suffix of every package family it publishes, which no
/// other publisher's signed package can carry.
const MS_PUBLISHER: &str = "_8wekyb3d8bbwe";

/// Who an MFT is, as the registry says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Identity {
    pub(crate) hardware: bool,
    pub(crate) clsid: Option<windows::core::GUID>,
    pub(crate) package: Option<String>,
}

/// Whether a decoder MFT is Microsoft's own software one (`mf-ms`): one of its CLSIDs, or a
/// package Microsoft published. Anything else fails closed (a missing CLSID proves nothing).
pub(crate) fn microsoft(id: &Identity) -> bool {
    if id.hardware {
        return false;
    }
    match (&id.clsid, &id.package) {
        (Some(c), _) => MS_DECODERS.contains(c),
        (None, Some(p)) => p.starts_with("Microsoft.") && p.ends_with(MS_PUBLISHER),
        (None, None) => false,
    }
}

fn is_ours(f: &sys::Found) -> bool {
    microsoft(&Identity {
        hardware: f.hardware,
        clsid: f.clsid,
        package: f.package.clone(),
    })
}

/// Codecs a test hides, as if their MFTs were not installed (`testing::hide_decoders`).
fn hidden() -> &'static Mutex<Vec<VideoCodec>> {
    static H: OnceLock<Mutex<Vec<VideoCodec>>> = OnceLock::new();
    H.get_or_init(|| Mutex::new(Vec::new()))
}

/// The guidance for a codec with no Media Foundation decoder here.
fn gap_of(codec: VideoCodec) -> Option<Gap> {
    match codec {
        VideoCodec::Hevc => Some(Gap::HevcExtensions),
        VideoCodec::Av1 => Some(Gap::Av1Extension),
        _ => None,
    }
}

/// `CODEC_UNAVAILABLE {guidance: mediaFeaturePack}`: no Media Foundation on this machine.
pub(crate) fn missing(codec: &str, m: sys::Missing) -> CoreError {
    format::unavailable(
        codec,
        Some(Gap::MediaFeaturePack),
        json!({ "backend": "mf-ms", "hresult": m.0 }),
    )
}

/// The best decoder MFT of `kind` for `codec` (on the adapter `luid` names), or why none.
pub(crate) fn choose(
    mf: &sys::Mfplat,
    kind: Kind,
    codec: VideoCodec,
    luid: Option<u64>,
) -> Result<sys::Found, CoreError> {
    let name = crate::registry::codec_name(codec);
    let none = || {
        let gap = if kind == Kind::Ms {
            gap_of(codec)
        } else {
            None
        };
        format::unavailable(&name, gap, json!({ "backend": kind.name() }))
    };
    let Some(subtype) = format::subtype(codec) else {
        return Err(none());
    };
    if hidden()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(&codec)
    {
        return Err(none());
    }
    let list = sys::decoders(mf, &subtype, luid).map_err(|hr| {
        format::unavailable(
            &name,
            None,
            json!({ "backend": kind.name(), "hresult": hr }),
        )
    })?;
    match kind {
        Kind::Ms => list.into_iter().find(is_ours).ok_or_else(none),
        Kind::Hw | Kind::Dx12 => Err(none()),
    }
}

/// How long an availability check (an MFT enumeration, a creation) may take: a driver that
/// stalls there would otherwise hold `open_decoder`/`open_encoder` before any session deadline
/// runs. Past it the answer is "not available" (and not cached: asked again next time).
const AVAILABILITY_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// `check` on a thread of its own, its answer if it gives one within [`AVAILABILITY_WAIT`]. One
/// check per `key` runs at a time: asked again while it is stuck (a driver that never returns),
/// the caller waits on that check instead of starting another thread.
pub(crate) fn bounded(key: String, check: impl FnOnce() -> bool + Send + 'static) -> Option<bool> {
    bounded_for(key, AVAILABILITY_WAIT, check)
}

/// A check in flight: its answer once it has one.
type Flight = Arc<(Mutex<Option<bool>>, std::sync::Condvar)>;

fn flights() -> &'static Mutex<HashMap<String, Flight>> {
    static F: OnceLock<Mutex<HashMap<String, Flight>>> = OnceLock::new();
    F.get_or_init(|| Mutex::new(HashMap::new()))
}

fn bounded_for(
    key: String,
    wait: std::time::Duration,
    check: impl FnOnce() -> bool + Send + 'static,
) -> Option<bool> {
    let flight = {
        let mut all = flights().lock().unwrap_or_else(PoisonError::into_inner);
        match all.get(&key) {
            Some(f) => f.clone(),
            None => {
                let f = Flight::default();
                let (done, k) = (f.clone(), key.clone());
                let run = move || {
                    // A check that panics answers "not available".
                    let b = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
                    // Gone from the flights before its answer is out: whoever asks next checks
                    // afresh; only those already waiting take this answer.
                    flights()
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .remove(&k);
                    *done.0.lock().unwrap_or_else(PoisonError::into_inner) =
                        Some(b.unwrap_or(false));
                    done.1.notify_all();
                };
                // No thread to be had (resources): not available, asked again next time.
                std::thread::Builder::new().spawn(run).ok()?;
                all.insert(key, f.clone());
                f
            }
        }
    };
    let (answer, cv) = &*flight;
    let answer = answer.lock().unwrap_or_else(PoisonError::into_inner);
    let (answer, _) = cv
        .wait_timeout_while(answer, wait, |a| a.is_none())
        .unwrap_or_else(PoisonError::into_inner);
    *answer
}

/// `e` (`CODEC_UNAVAILABLE` from the registry) with the `mediaFeaturePack` guidance and fix when
/// Media Foundation is missing and would have served `codec` (an N edition).
pub(crate) fn explain(e: CoreError, codec: VideoCodec) -> CoreError {
    let ours = matches!(
        codec,
        VideoCodec::H264 | VideoCodec::Hevc | VideoCodec::Vp9 | VideoCodec::Av1
    );
    if !ours || e.code != "CODEC_UNAVAILABLE" || media_foundation() {
        return e;
    }
    let r = crate::probe::guidance::row(Gap::MediaFeaturePack);
    let mut e = e;
    if let Some(d) = e.details.as_object_mut() {
        d.insert("guidance".into(), json!(r.code));
    }
    e.with_fix(r.fix)
}

/// Whether a decoder MFT of `kind` takes `codec` here (cached per process).
fn available(kind: Kind, codec: VideoCodec, luid: Option<u64>) -> bool {
    // No Media Foundation (an N edition, or the test hook hiding it) answers before the cache,
    // and is never cached: the hook lifts.
    if sys::startup().is_err() {
        return false;
    }
    if hidden()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(&codec)
    {
        return false;
    }
    type Seen = Mutex<HashMap<(Kind, VideoCodec, Option<u64>), bool>>;
    static SEEN: OnceLock<Seen> = OnceLock::new();
    let seen = SEEN.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(&b) = seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&(kind, codec, luid))
    {
        return b;
    }
    let Some(b) = bounded(format!("dec {kind:?} {codec:?} {luid:?}"), move || {
        sys::startup().is_ok_and(|mf| choose(mf, kind, codec, luid).is_ok())
    }) else {
        return false;
    };
    seen.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert((kind, codec, luid), b);
    b
}

/// The 4:2:0 formats Media Foundation's decoders take: H.264 8-bit, HEVC Main/Main10, AV1 Main
/// and VP9 at 8 or 10 bits.
fn format_ok(s: &StreamDesc) -> bool {
    let yuv420 = s.chroma == Chroma::Yuv420;
    yuv420
        && match s.codec {
            VideoCodec::H264 => s.bit_depth == 8,
            VideoCodec::Hevc => {
                matches!(s.bit_depth, 8 | 10)
                    && matches!(s.profile, None | Some(Profile::Main | Profile::Main10))
            }
            VideoCodec::Av1 => {
                matches!(s.bit_depth, 8 | 10) && matches!(s.profile, None | Some(Profile::Main))
            }
            VideoCodec::Vp9 => matches!(s.bit_depth, 8 | 10),
            _ => false,
        }
}

/// Microsoft's Media Foundation decoders (`mf-ms`).
pub struct MfDecoderBackend {
    /// The adapter a session whose config names none makes its device on (the probe's
    /// fixtures open decoders directly).
    session_adapter: Option<AdapterBinding>,
}

impl MfDecoderBackend {
    /// Microsoft's decoders (`mf-ms`), sessions on the default adapter (the most video memory) unless named.
    pub fn microsoft() -> MfDecoderBackend {
        MfDecoderBackend {
            session_adapter: None,
        }
    }

    /// Microsoft's decoders, sessions on `adapter` unless their config names another.
    pub fn on(adapter: Option<AdapterBinding>) -> MfDecoderBackend {
        MfDecoderBackend {
            session_adapter: adapter,
        }
    }
}

impl DecoderBackend for MfDecoderBackend {
    fn entry(&self) -> &'static BackendEntry {
        entry(Kind::Ms.name())
    }

    /// Decodes on the GPU when it can (through DXVA on the session's adapter); a frame says
    /// whether it was (`DecodedFrame::hw`).
    fn hw(&self) -> bool {
        true
    }

    /// Bound to no one adapter: a session's device is made on the adapter it names.
    fn adapter(&self) -> Option<AdapterBinding> {
        None
    }

    fn decodes(&self, s: &StreamDesc) -> bool {
        format_ok(s) && available(Kind::Ms, s.codec, None)
    }

    fn open(&self, cfg: &DecoderConfig) -> Result<Box<dyn VideoDecoder>, CoreError> {
        let mut cfg = *cfg;
        cfg.adapter = cfg.adapter.or(self.session_adapter);
        Ok(Box::new(decode::open(&cfg, Kind::Ms)?))
    }
}

/// The adapter `luid` names (else the first hardware one), as a binding with its PCI ids.
pub fn adapter(luid: Option<u64>) -> Option<AdapterBinding> {
    let a = sys::adapter(luid).ok()?;
    Some(AdapterBinding {
        id: AdapterId {
            vendor_id: a.vendor_id,
            device_id: a.device_id,
            driver_major: a.driver_major,
        },
        luid: Some(a.luid),
    })
}

/// Whether this machine has Media Foundation (`false` on an N edition without the Media
/// Feature Pack).
pub fn media_foundation() -> bool {
    sys::startup().is_ok()
}

/// Whether this is an LTSC edition (no Store: the codec extensions may be missing).
pub fn ltsc() -> bool {
    sys::ltsc()
}

/// Whether Microsoft's decoder for `codec` is installed (`HevcExtensions`/`Av1Extension`
/// when not).
pub fn decodes(codec: VideoCodec) -> bool {
    available(Kind::Ms, codec, None)
}

/// Microsoft's decoders on `adapter` (the compositor's) before dav1d, its H.264 encoders
/// (the adapter's GPU vendor's MFT, then Microsoft's AVC DX12 one on it, 6B-1 OD2, then
/// Microsoft's software MFT) before SVT-AV1: what Task 8's probe lists on Windows.
pub fn platform(adapter: Option<AdapterBinding>) -> ProbeResult {
    let decoders: Vec<Arc<dyn DecoderBackend>> = vec![
        Arc::new(MfDecoderBackend::on(adapter)),
        Arc::new(crate::av1::Dav1dBackend),
    ];
    let encoders: Vec<Arc<dyn EncoderBackend>> = vec![
        Arc::new(MfEncoderBackend::hardware(adapter)),
        Arc::new(MfEncoderBackend::dx12(adapter)),
        Arc::new(MfEncoderBackend::microsoft()),
        Arc::new(crate::av1::SvtBackend),
    ];
    ProbeResult::new(decoders, encoders).on_adapter(adapter)
}

/// Test hooks: a Media Foundation decoder whose device can be lost and inspected, and codecs
/// hidden as if not installed.
#[cfg(feature = "testing")]
pub mod testing {
    use super::*;

    /// Hides (or shows again) `codec`'s decoder MFTs, as on a machine without its extension.
    pub fn hide_decoders(codec: VideoCodec, hide: bool) {
        let mut h = hidden().lock().unwrap_or_else(PoisonError::into_inner);
        h.retain(|c| *c != codec);
        if hide {
            h.push(codec);
        }
    }

    /// Hardware encoder MFTs stop producing output once they have a picture (as a hung driver
    /// would); their sessions' threads stay blocked until this is called with `false`.
    pub fn stall_hardware_encoders(stall: bool) {
        encode::stall_hardware(stall)
    }

    /// Hides (or shows again) the GPU vendors' hardware H.264 encoder MFTs, as on a GPU whose
    /// driver has none (Microsoft's AVC DX12 one stays).
    pub fn hide_vendor_encoders(hide: bool) {
        encode::hide_vendor(hide)
    }

    /// Starts (`true`) or stops logging the in-band SPS and PPS the H.264 encoders' streams
    /// carry; stopping returns them, in stream order (6E Task 33: a record equals its stream's).
    pub fn log_parameter_sets(on: bool) -> Vec<Vec<u8>> {
        encode::log_sets(on)
    }

    /// Starts (`true`) or stops logging [`hardware_decode`]'s queries; stopping returns them
    /// (codec, bit depth, adapter LUID asked for).
    pub fn log_dxva(on: bool) -> Vec<(VideoCodec, u8, Option<u64>)> {
        dxva::log(on)
    }

    /// Microsoft's AAC encoder writes profile level `indication` (0x2C: HE-AAC, to make HE-AAC
    /// for the decoder) until set back to 0 (its own choice for the layout).
    pub fn aac_encoder_profile(indication: u32) {
        crate::audio::os::mf::encoder_profile(indication)
    }

    /// The next output of Microsoft's AAC decoder acts as a stream change (once).
    pub fn aac_decoder_stream_change() {
        crate::audio::os::mf::force_stream_change()
    }

    /// Behaves as an N edition without the Media Feature Pack (or stops).
    pub fn hide_media_foundation(hide: bool) {
        sys::hide_media_foundation(hide)
    }

    /// The LUIDs of this machine's hardware adapters, in DXGI's order: not a software adapter,
    /// not Microsoft's (WARP, the Basic Render Driver a GPU-less VM has, #228).
    pub fn adapters() -> Vec<u64> {
        sys::adapters()
            .map(|v| {
                v.into_iter()
                    .filter(|(_, a)| !a.software && a.vendor_id != MICROSOFT)
                    .map(|(_, a)| a.luid)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub struct Inspectable(decode::MfDecoder);

    /// Opens `cfg.track` on Microsoft's decoder directly (no registry).
    pub fn open(cfg: &DecoderConfig) -> Result<Inspectable, CoreError> {
        decode::open(cfg, Kind::Ms).map(Inspectable)
    }

    impl Inspectable {
        /// The LUID of the adapter the decoder's D3D11 device is on (`None`: system memory).
        pub fn device_luid(&self) -> Option<u64> {
            self.0.device_luid()
        }

        /// The next packet finds the device removed.
        pub fn lose_device_next(&mut self) {
            self.0.lose_device_next()
        }

        /// Sessions made so far: one at open, one per rebuild.
        pub fn sessions_made(&self) -> u64 {
            self.0.sessions_made()
        }

        pub fn set_rebuild_window(&mut self, w: std::time::Duration) {
            self.0.set_rebuild_window(w)
        }

        pub fn decoder(&mut self) -> &mut dyn VideoDecoder {
            &mut self.0
        }
    }
}

#[cfg(test)]
mod tests;
