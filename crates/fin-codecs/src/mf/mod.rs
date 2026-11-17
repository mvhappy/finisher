//! Media Foundation (Windows 11; plan 6B-1 Tasks 6–7, spec §6.1–6.2, arch §27.3): decoding
//! H.264, HEVC Main/Main10 (with the HEVC Video Extensions), AV1 (with the AV1 Video
//! Extension) and VP9 to NV12 or P010 on the compositor's adapter. HDR stays HDR (P010 with its
//! tags): the compositor's shader tone-maps it (Decision 9; no OS tone mapping here).
//!
//! Backends (Decision 3): **`mf-ms`** (class `os`) is Microsoft's own decoder MFT of a codec,
//! the built-in H.264 decoder or a Store video extension's, given a D3D11 device on the
//! compositor's adapter (hardware decode through DXVA) when it takes one; **`mf-hw`** (class
//! `gpu`) is a hardware decoder MFT a GPU vendor registers for that adapter
//! (`MFTEnum2` with `MFT_ENUM_ADAPTER_LUID`), when one exists. A software MFT of anyone else
//! (a codec pack) is never used: it has no backend row.
//!
//! An N edition without the Media Feature Pack has no `mfplat.dll`: nothing links it, so the
//! worker still starts, every Media Foundation backend reports `CODEC_UNAVAILABLE` with
//! `mediaFeaturePack` guidance, and dav1d still decodes AV1.
//!
//! `unsafe` lives only in `sys` (`sys.rs`, `sys/`).

mod decode;
mod format;
#[allow(unsafe_code)]
mod sys;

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

/// Which decoder MFT a backend uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    /// Microsoft's own (class `os`).
    Ms,
    /// A GPU vendor's hardware MFT on one adapter (class `gpu`).
    Hw,
}

impl Kind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::Ms => "mf-ms",
            Kind::Hw => "mf-hw",
        }
    }
}

/// The PCI vendor id DXGI and the MFT registry give Microsoft (WARP, the DX12 MFTs).
pub(crate) const MICROSOFT: u32 = 0x1414;

/// Microsoft's decoder MFTs by CLSID (a Store video extension's MFT has none: the package
/// activates it).
const MS_DECODERS: [windows::core::GUID; 3] = [
    CLSID_MSH264DecoderMFT,
    CLSID_MSH265DecoderMFT,
    CLSID_MSVPxDecoder,
];

/// Whether `f` is the `kind` of decoder: a hardware MFT of a GPU vendor (`Hw`; one naming no
/// vendor counts, fail closed), or a software MFT of Microsoft's (`Ms`).
fn is(kind: Kind, f: &sys::Found) -> bool {
    match kind {
        Kind::Hw => f.hardware && f.vendor != Some(MICROSOFT),
        Kind::Ms => !f.hardware && f.clsid.is_none_or(|c| MS_DECODERS.contains(&c)),
    }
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
    list.into_iter().find(|f| is(kind, f)).ok_or_else(none)
}

/// Whether a decoder MFT of `kind` takes `codec` here (cached per process).
fn available(kind: Kind, codec: VideoCodec, luid: Option<u64>) -> bool {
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
    let b = sys::startup().is_ok_and(|mf| choose(mf, kind, codec, luid).is_ok());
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

/// A Media Foundation decoder backend.
pub struct MfDecoderBackend {
    kind: Kind,
    /// The adapter a `mf-hw` MFT belongs to (`None`: whichever a session names).
    adapter: Option<AdapterBinding>,
}

impl MfDecoderBackend {
    /// Microsoft's decoders (`mf-ms`).
    pub fn microsoft() -> MfDecoderBackend {
        MfDecoderBackend {
            kind: Kind::Ms,
            adapter: None,
        }
    }

    /// The hardware decoder MFTs of `adapter`'s GPU vendor (`mf-hw`).
    pub fn hardware(adapter: Option<AdapterBinding>) -> MfDecoderBackend {
        MfDecoderBackend {
            kind: Kind::Hw,
            adapter,
        }
    }

    fn luid(&self, cfg: Option<AdapterBinding>) -> Option<u64> {
        cfg.or(self.adapter).and_then(|a| a.luid)
    }
}

impl DecoderBackend for MfDecoderBackend {
    fn entry(&self) -> &'static BackendEntry {
        entry(self.kind.name())
    }

    /// Both decode on the GPU when they can (Microsoft's through DXVA on the session's
    /// adapter); a frame says whether it was (`DecodedFrame::hw`).
    fn hw(&self) -> bool {
        true
    }

    fn adapter(&self) -> Option<AdapterBinding> {
        self.adapter
    }

    fn decodes(&self, s: &StreamDesc) -> bool {
        format_ok(s) && available(self.kind, s.codec, self.luid(None))
    }

    fn open(&self, cfg: &DecoderConfig) -> Result<Box<dyn VideoDecoder>, CoreError> {
        let mut cfg = *cfg;
        cfg.adapter = cfg.adapter.or(self.adapter);
        Ok(Box::new(decode::open(&cfg, self.kind)?))
    }
}

/// The adapter `luid` names (else the first hardware one), as a binding with its PCI ids.
pub fn adapter(luid: Option<u64>) -> Option<AdapterBinding> {
    let a = sys::adapter(luid).ok()?;
    Some(AdapterBinding {
        id: AdapterId {
            vendor_id: a.vendor_id,
            device_id: a.device_id,
            driver_major: None,
        },
        luid: Some(a.luid),
    })
}

/// Whether this machine has Media Foundation (`false` on an N edition without the Media
/// Feature Pack).
pub fn media_foundation() -> bool {
    sys::startup().is_ok()
}

/// Whether Microsoft's decoder for `codec` is installed (`HevcExtensions`/`Av1Extension`
/// when not).
pub fn decodes(codec: VideoCodec) -> bool {
    available(Kind::Ms, codec, None)
}

/// Media Foundation's decoders on `adapter` (the compositor's) before dav1d, and SVT-AV1:
/// what Task 8's probe lists on Windows.
pub fn platform(adapter: Option<AdapterBinding>) -> ProbeResult {
    let decoders: Vec<Arc<dyn DecoderBackend>> = vec![
        Arc::new(MfDecoderBackend::microsoft()),
        Arc::new(MfDecoderBackend::hardware(adapter)),
        Arc::new(crate::av1::Dav1dBackend),
    ];
    let encoders: Vec<Arc<dyn EncoderBackend>> = vec![Arc::new(crate::av1::SvtBackend)];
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

    /// Behaves as an N edition without the Media Feature Pack (or stops).
    pub fn hide_media_foundation(hide: bool) {
        sys::hide_media_foundation(hide)
    }

    /// The LUIDs of this machine's hardware adapters, in DXGI's order.
    pub fn adapters() -> Vec<u64> {
        sys::adapters()
            .map(|v| {
                v.into_iter()
                    .filter(|(_, a)| !a.software)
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
