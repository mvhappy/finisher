//! Backend choice (plan 6B-1 Task 3, spec §6.1–6.2): which decoder serves a stream and which
//! encoders may serve an encode. A [`ProbeResult`] lists the backends this machine has (the
//! capability probe's [`crate::probe::backends`], Task 8); [`open_decoder`] takes the first that
//! decodes the stream's codec, profile and bit depth, OS before GPU before software, and
//! [`open_encoder`] filters its candidates through `fin_media::backend::encoder_allowed`, the
//! one policy function. **No other code opens an encoder** (`check-encoder-call-sites`).

use std::collections::VecDeque;
use std::sync::Arc;

use fin_container::CodecConfig;
use fin_core::CoreError;
use fin_media::VideoCodec;
use fin_media::backend::{BackendEntry, VendorClass, backend, encoder_allowed};
use fin_media::jobs::{BackendAvoid, Profile};
use serde_json::json;

use crate::config::{AdapterBinding, DecoderConfig, EncoderConfig, StreamDesc};
use crate::hung::EncoderSession;
pub use crate::hung::OpenToken;
use crate::session_decode::{
    DeadlineRule, DecoderFactory, DecoderHangs, DecoderSession, LocalDecoder, opens_in_session,
};
use crate::traits::{VideoDecoder, VideoEncoder};

/// The candidates [`encoder_allowed`] let through, in order: only [`open_encoder`] makes one
/// (the field is private to this module), and [`EncoderSession`] starts only from one.
pub(crate) struct Allowed(VecDeque<Arc<dyn EncoderBackend>>);

impl Allowed {
    pub(crate) fn into_inner(self) -> VecDeque<Arc<dyn EncoderBackend>> {
        self.0
    }
}

/// A decoder this machine has.
pub trait DecoderBackend: Send + Sync {
    fn entry(&self) -> &'static BackendEntry;
    /// Decodes on hardware.
    fn hw(&self) -> bool;
    /// The GPU a hardware decoder runs on (`None`: any, or none).
    fn adapter(&self) -> Option<AdapterBinding> {
        None
    }
    /// Decodes `s` (codec, profile and bit depth) on this machine.
    fn decodes(&self, s: &StreamDesc) -> bool;
    fn open(&self, cfg: &DecoderConfig) -> Result<Box<dyn VideoDecoder>, CoreError>;
    /// Opens a decoder on a [`DecoderSession`]'s thread (6B-2 Decision 3a): a stateless
    /// hardware decoder (`d3d11va`) is not `Send` and opens only here. Every other decoder
    /// opens with [`Self::open`] (a session's fallback after a hang).
    fn open_local(&self, cfg: &DecoderConfig) -> Result<Box<dyn LocalDecoder>, CoreError> {
        self.open(cfg).map(|d| Box::new(d) as Box<dyn LocalDecoder>)
    }
}

/// An encoder this machine has.
pub trait EncoderBackend: Send + Sync {
    fn entry(&self) -> &'static BackendEntry;
    /// Encodes on hardware, or prefers to: what candidates are ordered by and what the
    /// capability report shows before a session exists. An open session reports what it got
    /// ([`VideoEncoder::hardware`], [`EncoderSession::hw`]): VideoToolbox, asked for hardware,
    /// may fall back to its software encoder.
    fn hw(&self) -> bool;
    /// The GPU a hardware encoder runs on (`None`: any, or none).
    fn adapter(&self) -> Option<AdapterBinding> {
        None
    }
    /// Encodes `codec` (at `profile`, when one is asked for) on this machine.
    fn encodes(&self, codec: VideoCodec, profile: Option<Profile>) -> bool;
    /// For a backend that prefers hardware ([`Self::hw`]) but may run in software: the same
    /// backend held to software (same entry, `hw()` false, its sessions refuse a hardware
    /// encoder). What an export the plan takes as software opens (OD4, 6E Task 31). `None`
    /// (the default): no such mode.
    fn software(&self) -> Option<Arc<dyn EncoderBackend>> {
        None
    }
    /// Opens a session, on the session's own thread (set per-thread state up here). Only
    /// [`open_encoder`]'s session can call it (`OpenToken`).
    fn open(
        &self,
        cfg: &EncoderConfig,
        token: OpenToken,
    ) -> Result<Box<dyn VideoEncoder>, CoreError>;
}

/// The backends this machine has, in the order the probe found them.
#[derive(Clone)]
pub struct ProbeResult {
    decoders: Vec<Arc<dyn DecoderBackend>>,
    encoders: Vec<Arc<dyn EncoderBackend>>,
    /// The decoder class tried first ([`ProbeResult::preferring`]).
    prefer: Option<VendorClass>,
    /// The decoders and encoders never opened ([`ProbeResult::avoiding`]).
    avoid: BackendAvoid,
    /// The GPU a session binds to when its config names none ([`ProbeResult::on_adapter`]).
    adapter: Option<AdapterBinding>,
    /// The decoders that hung in this caps' sessions ([`ProbeResult::decoder_hangs`]), shared
    /// by every `ProbeResult` derived from this one.
    hangs: DecoderHangs,
}

impl std::fmt::Debug for ProbeResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names = |v: Vec<&str>| v.join(", ");
        f.debug_struct("ProbeResult")
            .field(
                "decoders",
                &names(self.decoders.iter().map(|d| d.entry().name).collect()),
            )
            .field(
                "encoders",
                &names(self.encoders.iter().map(|e| e.entry().name).collect()),
            )
            .finish()
    }
}

/// Preference by class: the OS's own, then a GPU vendor's, then ours, then the plugin.
fn rank(class: VendorClass) -> u8 {
    match class {
        VendorClass::Os => 0,
        VendorClass::Gpu => 1,
        VendorClass::Software => 2,
        VendorClass::Plugin => 3,
    }
}

impl ProbeResult {
    pub fn new(
        decoders: Vec<Arc<dyn DecoderBackend>>,
        encoders: Vec<Arc<dyn EncoderBackend>>,
    ) -> ProbeResult {
        ProbeResult {
            decoders,
            encoders,
            prefer: None,
            avoid: BackendAvoid::default(),
            adapter: None,
            hangs: DecoderHangs::default(),
        }
    }

    /// The decoders that hung in the sessions opened from these backends (and every
    /// `ProbeResult` derived from them: [`Self::preferring`], [`Self::avoiding`],
    /// [`Self::on_adapter`]). A worker retires after a job in which one hung (6B-2 Decision 9),
    /// and until then no session decoder that hung is a candidate again.
    pub fn decoder_hangs(&self) -> &DecoderHangs {
        &self.hangs
    }

    /// These backends recording hangs in `hangs` (a worker keeps one record across the
    /// `ProbeResult`s it makes).
    pub fn with_decoder_hangs(&self, hangs: DecoderHangs) -> ProbeResult {
        ProbeResult {
            hangs,
            ..self.clone()
        }
    }

    /// These backends with decoders of `class` tried before every other (then as
    /// [`Self::decoder_candidates`] orders them). A job whose cache key the host planned with a
    /// decoder class (`media.proxy`, `media.thumbs`) opens from this, so it decodes with the
    /// class the host planned from the capability report: a platform decoder the probe dropped
    /// (its fixture failed or timed out) is not the report's first, so the host planned another
    /// class, and the worker opens that one rather than the dropped decoder (plan 6B-1 Task 8
    /// review S1). A class nothing here decodes the stream with leaves the usual order (and the
    /// key check refuses the job: `PLAN_MISMATCH`).
    pub fn preferring(&self, class: VendorClass) -> ProbeResult {
        ProbeResult {
            prefer: Some(class),
            ..self.clone()
        }
    }

    /// These backends without the decoders and encoders `avoid` names for a codec: what the
    /// capability report the host planned with left out (`fin_media::jobs::BackendAvoid`: its
    /// dropped decoders and excluded encoders; plan 6B-1 Task 8 review round 2). Every media
    /// job opens from this, so a backend the probe found failing or hung is never opened for a
    /// job the host planned without it, whichever path decodes (an original, a proxy) or
    /// encodes. Unlike [`Self::preferring`] it removes rather than reorders: an avoided backend
    /// is no candidate at all. It replaces any earlier avoid set.
    pub fn avoiding(&self, avoid: &BackendAvoid) -> ProbeResult {
        ProbeResult {
            avoid: avoid.clone(),
            ..self.clone()
        }
    }

    /// These backends with every decoder and encoder session that names no adapter of its own
    /// bound to `adapter` (the compositor's, plan 6B-1 Task 6, arch §27.3): [`open_decoder`]
    /// and [`open_encoder`] fill a config's `adapter` from it, so a candidate bound to another
    /// GPU is skipped and a Media Foundation decoder makes its D3D11 device on this one. A
    /// worker sets it once its GPU is open; `None` (no GPU yet) leaves the OS's default adapter.
    pub fn on_adapter(&self, adapter: Option<AdapterBinding>) -> ProbeResult {
        ProbeResult {
            adapter,
            ..self.clone()
        }
    }

    /// The adapter sessions bind to when their config names none ([`Self::on_adapter`]).
    pub fn adapter(&self) -> Option<AdapterBinding> {
        self.adapter
    }

    /// 6A's backends: dav1d (AV1 decode) and SVT-AV1 (AV1 encode), in software.
    pub fn software_only() -> ProbeResult {
        ProbeResult::new(
            vec![Arc::new(crate::av1::Dav1dBackend)],
            vec![Arc::new(crate::av1::SvtBackend)],
        )
    }

    /// This OS's backends before 6A's software pair (the capability probe's
    /// [`crate::probe::backends`]): VideoToolbox decode and encode on macOS (Tasks 4–5), dav1d
    /// staying AV1's decoder fallback and SVT-AV1 its encoder; Media Foundation on Windows is
    /// owed (Tasks 6–8). Every media worker opens its decoders and encoders from it (Task 8).
    pub fn platform() -> ProbeResult {
        crate::probe::backends()
    }

    /// These backends with only the encoders `keep` keeps (an export's qualified hardware and
    /// software encoders, 6E Task 31); decoders, preference, avoid set and adapter as they are.
    pub fn keeping_encoders(&self, keep: impl Fn(&Arc<dyn EncoderBackend>) -> bool) -> ProbeResult {
        ProbeResult {
            encoders: self.encoders.iter().filter(|e| keep(e)).cloned().collect(),
            ..self.clone()
        }
    }

    /// These backends with each encoder replaced by what `f` makes of it, those it gives
    /// `None` for left out (the filter-map sibling of [`Self::keeping_encoders`]: an export's
    /// software-held encoders); decoders, preference, avoid set and adapter as they are.
    pub fn mapping_encoders(
        &self,
        f: impl Fn(&Arc<dyn EncoderBackend>) -> Option<Arc<dyn EncoderBackend>>,
    ) -> ProbeResult {
        ProbeResult {
            encoders: self.encoders.iter().filter_map(f).collect(),
            ..self.clone()
        }
    }

    pub fn decoders(&self) -> &[Arc<dyn DecoderBackend>] {
        &self.decoders
    }

    pub fn encoders(&self) -> &[Arc<dyn EncoderBackend>] {
        &self.encoders
    }

    /// The decoders that decode `s` (on `adapter`, when one is named and the decoder is bound
    /// to a GPU), are not avoided ([`Self::avoiding`]) and are no session decoder that hung
    /// ([`Self::decoder_hangs`]), in the order they are tried: the
    /// [`Self::preferring`] class first, when there is one; then hardware first (the
    /// compositor's adapter's hardware MFT before Microsoft's software decoder, arch §27.3),
    /// then by class (OS, GPU, software, plugin), then as probed.
    pub fn decoder_candidates(
        &self,
        s: &StreamDesc,
        adapter: Option<AdapterBinding>,
    ) -> Vec<Arc<dyn DecoderBackend>> {
        let mut v: Vec<_> = (self.decoders.iter())
            .filter(|d| d.decodes(s) && on(d.adapter(), adapter))
            .filter(|d| !self.avoid.decoder(d.entry().name, s.codec))
            .filter(|d| !(opens_in_session(d.entry().name) && self.hangs.hung(d.entry().name)))
            .cloned()
            .collect();
        let other = |d: &Arc<dyn DecoderBackend>| self.prefer.is_some_and(|c| c != d.entry().class);
        v.sort_by_key(|d| (other(d), !d.hw(), rank(d.entry().class)));
        v
    }

    /// The encoders that encode `codec` at `profile` and are not avoided ([`Self::avoiding`]),
    /// in the order they are tried: hardware first (a proxy takes the fastest; spec §7.1), then
    /// by class, then as probed. The policy is applied by [`open_encoder`], not here.
    pub fn encoder_candidates(
        &self,
        codec: VideoCodec,
        profile: Option<Profile>,
        adapter: Option<AdapterBinding>,
    ) -> Vec<Arc<dyn EncoderBackend>> {
        let mut v: Vec<_> = (self.encoders.iter())
            .filter(|e| e.entry().encode.contains(&codec) && e.encodes(codec, profile))
            .filter(|e| on(e.adapter(), adapter))
            .filter(|e| !self.avoid.encoder(e.entry().name, codec))
            .cloned()
            .collect();
        v.sort_by_key(|e| (!e.hw(), rank(e.entry().class)));
        v
    }
}

/// A backend bound to `bound` may serve a session asked for `want`: when both name a GPU, the
/// same one (by LUID when both have one, else by ids).
fn on(bound: Option<AdapterBinding>, want: Option<AdapterBinding>) -> bool {
    match (bound, want) {
        (Some(b), Some(w)) => match (b.luid, w.luid) {
            (Some(x), Some(y)) => x == y,
            _ => b.id.vendor_id == w.id.vendor_id && b.id.device_id == w.id.device_id,
        },
        _ => true,
    }
}

/// `CODEC_UNAVAILABLE` for a codec nothing here serves.
pub(crate) fn unavailable(codec: &str, direction: &str) -> CoreError {
    CoreError::new(
        "CODEC_UNAVAILABLE",
        format!("no {codec} {direction}r on this machine"),
    )
    .with_details(json!({ "codec": codec, "direction": direction, "os": std::env::consts::OS }))
    .with_fix("see `fin media caps` for what this machine decodes; the codec plugin adds more")
}

pub(crate) fn codec_name(codec: VideoCodec) -> String {
    serde_json::to_value(codec)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default()
}

/// A decoder for `cfg.track`: the first candidate that decodes its codec, profile and bit
/// depth and opens (one that fails to open gives way to the next); `CODEC_UNAVAILABLE` when
/// none decodes it, else the last candidate's error. A `d3d11va` candidate opens inside a
/// [`DecoderSession`] (6B-2 Decision 9) with the candidates after it as its fallbacks; every
/// other decoder opens as in 6B-1.
pub fn open_decoder(
    cfg: &DecoderConfig,
    caps: &ProbeResult,
) -> Result<Box<dyn VideoDecoder>, CoreError> {
    if matches!(
        cfg.track.config,
        CodecConfig::Aac { .. } | CodecConfig::Opus { .. }
    ) {
        return Err(unavailable("audio", "decode"));
    }
    let s = cfg.stream();
    let mut cfg = *cfg;
    cfg.adapter = cfg.adapter.or(caps.adapter);
    let mut last = None;
    let candidates = caps.decoder_candidates(&s, cfg.adapter);
    for (i, d) in candidates.iter().enumerate() {
        // A stateless hardware decoder opens inside a session, with every candidate after it
        // as its fallbacks (6B-2 Decision 9): the session tries them all.
        if opens_in_session(d.entry().name) {
            let rest = candidates[i..]
                .iter()
                .cloned()
                .map(DecoderFactory::of)
                .collect();
            match DecoderSession::spawn(rest, &cfg, DeadlineRule::DECODE, &caps.hangs) {
                Ok(session) => return Ok(Box::new(session)),
                Err(e) => {
                    last = Some(e);
                    break;
                }
            }
        }
        match d.open(&cfg) {
            Ok(dec) => return Ok(dec),
            Err(e) => last = Some(e),
        }
    }
    let e = last.unwrap_or_else(|| unavailable(&codec_name(s.codec), "decode"));
    // Windows: an N edition's missing Media Foundation is the reason, with its fix.
    #[cfg(windows)]
    let e = crate::mf::explain(e, s.codec);
    Err(e)
}

/// An encoder session for `cfg`: the candidates that encode its codec, filtered by
/// [`encoder_allowed`] for `cfg.purpose`, tried in order (one that fails to open gives way to
/// the next, and the rest stay as fallbacks for `ENCODER_HUNG`, plan 6B-1 Decision 20).
/// `CODEC_UNAVAILABLE` when none encodes the codec, or (with the policy's reason) when the
/// policy refuses every one; `ENCODE_FAILED {reason: bFrames}` for B-frames (`Gop::b_frames`)
/// outside a test fixture (frame-accurate seeks, Decision 8).
pub fn open_encoder(cfg: &EncoderConfig, caps: &ProbeResult) -> Result<EncoderSession, CoreError> {
    open_encoder_within(cfg, caps, None)
}

/// [`open_encoder`], its session's `ENCODER_HUNG` deadline `deadline` when given instead of
/// the config's (the capability probe's retry of a test clip that missed it, #1018; never a
/// job's encoder).
pub(crate) fn open_encoder_within(
    cfg: &EncoderConfig,
    caps: &ProbeResult,
    deadline: Option<std::time::Duration>,
) -> Result<EncoderSession, CoreError> {
    if cfg.gop.b_frames && !cfg.purpose.test_fixture() {
        return Err(CoreError::new(
            "ENCODE_FAILED",
            "B-frames are for test fixtures only (proxies and exports seek frame-accurately)",
        )
        .with_details(json!({ "reason": "bFrames", "purpose": cfg.purpose })));
    }
    let mut cfg = cfg.clone();
    cfg.adapter = cfg.adapter.or(caps.adapter);
    let candidates = caps.encoder_candidates(cfg.codec, cfg.profile, cfg.adapter);
    let Some(first) = candidates.first() else {
        let e = unavailable(&codec_name(cfg.codec), "encode");
        #[cfg(windows)]
        let e = crate::mf::explain(e, cfg.codec);
        return Err(e);
    };
    let refusal = encoder_allowed(first.entry().class, cfg.codec, cfg.purpose)
        .err()
        .map(|r| r.to_error(first.entry().name));
    let allowed: Vec<_> = candidates
        .iter()
        .filter(|e| encoder_allowed(e.entry().class, cfg.codec, cfg.purpose).is_ok())
        .cloned()
        .collect();
    if allowed.is_empty() {
        return Err(refusal.expect("the first candidate was refused"));
    }
    EncoderSession::start(cfg, Allowed(allowed.into()), deadline)
}

/// The policy table's entry for `name` (a backend's own `entry()`).
pub(crate) fn entry(name: &str) -> &'static BackendEntry {
    backend(name).unwrap_or_else(|| panic!("{name} is not in fin_media::backend::BACKENDS"))
}
