//! VideoToolbox encode (plan 6B-1 Task 5, spec §6.2, §7.1): H.264 High 8-bit for proxies (and
//! 6E's exports), HEVC Main and Main 10 for test fixtures only. Class `os`.
//!
//! The policy is not decided here: [`VideoToolboxEncoderBackend::encodes`] claims HEVC for
//! every purpose and `open_encoder` refuses it through `fin_media::backend::encoder_allowed`
//! for anything but `EncodePurpose::TestFixture`; only `open_encoder`'s session can call
//! `open` (`OpenToken`), and this file is the only caller of [`VtCompressor::new`] and the only
//! one to name [`VtEncoder`], whose `open` is private (`scripts/check-encoder-call-sites.mjs`).
//!
//! - Hardware is asked for, not required: [`VideoToolboxEncoderBackend::hw`] is that preference
//!   (candidate order), and the session reports what it got (`UsingHardwareAcceleratedVideo
//!   Encoder`, read after the primer) through `VideoEncoder::hardware` to `EncoderSession::hw`.
//!   Its software-held variant (`EncoderBackend::software`, for an export planned as software)
//!   disables hardware and refuses a session that is not software (`hardwareSession`).
//! - No frame reordering (B-frames) unless the GOP asks (`open_encoder` refuses that outside
//!   test fixtures, Decision 8); real time off; keyframes at most every `gop.interval()` frames
//!   and its duration; intra-only by a keyframe interval of 1 with temporal compression off
//!   (Decision 8); closed GOPs (HEVC's `AllowOpenGOP` off; H.264 keyframes are IDR).
//! - Rate: `Vbr {bps}` is `AverageBitRate`; `Crf(q)` is `Quality` `1 − q/63` (SVT-AV1's scale
//!   onto VideoToolbox's, linearly); `Cqp(q)` bounds every frame's QP to `q`.
//! - An export's (or a QA render's) VBR H.264 (6E Task 20, `export_limits`) signals the level
//!   the export derives and reports (`fin_media::export::fit::h264_level` of its size, rate and
//!   bitrate: ITU-T H.264 Table A-1) instead of VideoToolbox's auto level, and limits any one
//!   second to `fit::h264_peak` (`DataRateLimits`). The limit steers VideoToolbox's rate
//!   control, it does not re-encode: frames it encodes before its rate control has seen the
//!   content can pass it on heavy grain (41 Mbit in the first second of ±32 grain at 12 Mb/s),
//!   which the level's own HRD absorbs (#249: `apple_encode.rs`
//!   `export_on_heavy_grain_fits_the_level_hrd`). VideoToolbox names High 3.0 to 5.2: a frame
//!   that needs less signals 3.0 (a stream within a lower level is within 3.0 too), one that
//!   needs more is `ENCODE_FAILED {reason: level}`. Proxies keep the auto level and no limit.
//! - The `avcC`/`hvcC` record is known before the first frame (muxers write the track first):
//!   `open` encodes one grey primer picture, takes the record from its format description and
//!   drops its sample; the first real picture is forced to a keyframe (IDR), and every later
//!   sample's record must equal it (`ENCODE_FAILED {reason: configChanged}` otherwise).
//! - Every packet carries the pts its picture was sent with; one packet per picture (a dropped
//!   frame is `ENCODE_FAILED {reason: dropped}`, a sample for no picture `unknownFrame`, one
//!   whose bytes cannot be read `unreadable`). Without reordering `dts == pts`; with it (test
//!   fixtures), `dts` is VideoToolbox's decode time counted in frames back from `pts`, so it is
//!   in `pts`'s units only when `pts` counts frames (0, 1, 2 …, as `fixture::pattern_clip`
//!   sends them; the muxer there takes decode times from its own table). `ENCODER_HUNG` is the
//!   session's (`hung.rs`).

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use fin_container::CodecConfig;
use fin_core::{CoreError, Rational};
use fin_media::backend::{BackendEntry, EncodePurpose};
use fin_media::export::fit;
use fin_media::jobs::Profile;
use fin_media::{ColourTags, Matrix, PixelFormat, Primaries, Range, Size, Transfer, VideoCodec};
use serde_json::{Value, json};

use super::format::{NV12_FULL, NV12_VIDEO, P010_FULL, P010_VIDEO};
use super::session::{BACKEND, lost};
use super::sys::{
    CvColour, CvMatrix, CvPrimaries, CvTransfer, Encoded, H264_LEVELS, Image, PlaneMut,
    ProfileLevel, Prop, RateLimit, Status, VtCompressor,
};
use crate::config::{EncoderConfig, Gop, RateControl};
use crate::frame::{EncodedPacket, RawFrame};
use crate::registry::{EncoderBackend, OpenToken, codec_name, entry, unavailable};
use crate::traits::VideoEncoder;

/// VideoToolbox as a registry encoder: hardware preferred, class `os`.
pub struct VideoToolboxEncoderBackend;

impl EncoderBackend for VideoToolboxEncoderBackend {
    fn entry(&self) -> &'static BackendEntry {
        entry("videotoolbox")
    }

    /// Hardware is what VideoToolbox is asked for (candidate order); an open session reports
    /// whether it got it (`EncoderSession::hw`).
    fn hw(&self) -> bool {
        true
    }

    /// H.264 High (8-bit); HEVC Main and Main 10, which the policy allows only for test
    /// fixtures (not decided here). None where VideoToolbox makes no session
    /// (`super::videotoolbox_available`).
    fn encodes(&self, codec: VideoCodec, profile: Option<Profile>) -> bool {
        let claims = match codec {
            VideoCodec::H264 => matches!(profile, None | Some(Profile::High)),
            VideoCodec::Hevc => matches!(profile, None | Some(Profile::Main | Profile::Main10)),
            _ => false,
        };
        claims && super::videotoolbox_available()
    }

    fn open(&self, cfg: &EncoderConfig, _: OpenToken) -> Result<Box<dyn VideoEncoder>, CoreError> {
        Ok(Box::new(VtEncoder::open(cfg, true)?))
    }

    fn software(&self) -> Option<Arc<dyn EncoderBackend>> {
        Some(Arc::new(VtSoftware))
    }
}

/// VideoToolbox held to software (an export the plan takes as software, 6E Batch J review):
/// hardware disabled, and a session that still reports hardware (or nothing) after its primer
/// is `ENCODE_FAILED {reason: hardwareSession}`, on every open and restart.
struct VtSoftware;

impl EncoderBackend for VtSoftware {
    fn entry(&self) -> &'static BackendEntry {
        entry("videotoolbox")
    }

    fn hw(&self) -> bool {
        false
    }

    fn encodes(&self, codec: VideoCodec, profile: Option<Profile>) -> bool {
        VideoToolboxEncoderBackend.encodes(codec, profile)
    }

    fn open(&self, cfg: &EncoderConfig, _: OpenToken) -> Result<Box<dyn VideoEncoder>, CoreError> {
        Ok(Box::new(VtEncoder::open(cfg, false)?))
    }
}

/// The VideoToolbox gate's check (`super::videotoolbox_available`, #228): a 64 × 64 H.264
/// encoder opened as a proxy's is (made, configured, its primer encoded), then dropped.
pub(super) fn session_check() -> Result<(), CoreError> {
    let cfg = EncoderConfig {
        codec: VideoCodec::H264,
        profile: None,
        size: Size::new(64, 64),
        rate: Rational::from_int(30),
        gop: Gop {
            key_every_frames: 30,
            closed: true,
            intra_only: false,
            b_frames: false,
        },
        rc: RateControl::Crf(38),
        purpose: EncodePurpose::Proxy,
        adapter: None,
        preset: None,
        threads: 1,
        colour: ColourTags::BT709,
    };
    VtEncoder::open(&cfg, true).map(drop)
}

/// `kVTCouldNotFindVideoEncoderErr`, `kVTVideoEncoderNotAvailableNowErr`: no encoder here.
const NO_ENCODER: [Status; 2] = [-12908, -12915];

/// The primer picture's tag (real pictures count from 1).
const PRIMER: u64 = 0;

fn failed(message: &str, details: Value) -> CoreError {
    let mut d = json!({ "backend": BACKEND.0 });
    if let (Some(d), Value::Object(m)) = (d.as_object_mut(), details) {
        d.extend(m);
    }
    CoreError::new("ENCODE_FAILED", format!("VideoToolbox {message}")).with_details(d)
}

/// A refused configuration: `ENCODE_FAILED {backend, reason}`.
fn refused(message: &str, reason: &str) -> CoreError {
    failed(message, json!({ "reason": reason }))
}

/// An OS status: the number, never its string; `lost` when the OS tore the session down.
fn status_failed(message: &str, status: Status, frame: Option<i64>) -> CoreError {
    failed(
        message,
        json!({ "status": status, "frame": frame, "lost": lost(status) }),
    )
}

/// `Quality` for an SVT-AV1 CRF (1…63 onto 1…0).
fn quality(crf: u8) -> f64 {
    (1.0 - f64::from(crf.min(63)) / 63.0).clamp(0.0, 1.0)
}

/// An export's H.264 level (`level_idc`) and data-rate limit (module docs); `None` for anything
/// but an export's or a QA render's VBR H.264.
fn export_limits(cfg: &EncoderConfig) -> Result<Option<(u8, RateLimit)>, CoreError> {
    let export = matches!(cfg.purpose, EncodePurpose::Export | EncodePurpose::QaRender);
    let (RateControl::Vbr { bps }, VideoCodec::H264, true) = (cfg.rc, cfg.codec, export) else {
        return Ok(None);
    };
    let profile = cfg.profile.unwrap_or(Profile::High);
    let level = fit::h264_level(cfg.size, cfg.rate, bps, profile).map_err(|_| {
        failed(
            "names no H.264 level for this size, rate and bitrate",
            json!({ "reason": "level", "level": null }),
        )
    })?;
    let idc = level.idc.max(H264_LEVELS[0]);
    if !H264_LEVELS.contains(&idc) {
        return Err(failed(
            "names no H.264 level above 5.2",
            json!({ "reason": "level", "level": level.to_string() }),
        ));
    }
    let peak = fit::h264_peak(level, bps, profile);
    let limit = RateLimit {
        bytes: i64::try_from(peak / 8).unwrap_or(i64::MAX),
        seconds: 1.0,
    };
    Ok(Some((idc, limit)))
}

/// The tags VideoToolbox writes in the stream's VUI (unknown ones left unset).
fn vui(c: &ColourTags) -> CvColour {
    CvColour {
        primaries: match c.primaries {
            Primaries::Bt709 => Some(CvPrimaries::Bt709),
            Primaries::Bt2020 => Some(CvPrimaries::Bt2020),
            Primaries::DisplayP3 => Some(CvPrimaries::P3D65),
            Primaries::Bt601_525 => Some(CvPrimaries::Smpte170),
            Primaries::Bt601_625 => Some(CvPrimaries::Ebu3213),
            Primaries::Unknown => None,
        },
        transfer: match c.transfer {
            Transfer::Bt709 => Some(CvTransfer::Bt709),
            Transfer::Pq => Some(CvTransfer::Pq),
            Transfer::Hlg => Some(CvTransfer::Hlg),
            Transfer::Srgb => Some(CvTransfer::Srgb),
            Transfer::Linear | Transfer::Unknown => None,
        },
        matrix: match c.matrix {
            Matrix::Bt709 => Some(CvMatrix::Bt709),
            Matrix::Bt601 => Some(CvMatrix::Bt601),
            Matrix::Bt2020Ncl => Some(CvMatrix::Bt2020),
            Matrix::Identity | Matrix::Unknown => None,
        },
    }
}

/// One VideoToolbox compression session (made only by [`VideoToolboxEncoderBackend::open`]).
struct VtEncoder {
    c: VtCompressor,
    /// The session encodes on hardware, when it says.
    hw: Option<bool>,
    size: Size,
    /// 10-bit pictures (P010 buffers).
    deep: bool,
    /// One frame's duration as `(value, timescale)`.
    tick: (i64, i32),
    reorder: bool,
    config: CodecConfig,
    atom: Vec<u8>,
    /// Pictures sent, the primer included: the next picture's tag and time in ticks.
    seq: u64,
    /// The caller's pts by tag, until its packet comes out.
    pts: HashMap<u64, i64>,
    out: VecDeque<EncodedPacket>,
}

impl VtEncoder {
    fn open(cfg: &EncoderConfig, hardware: bool) -> Result<VtEncoder, CoreError> {
        let codec = codec_name(cfg.codec);
        let export = export_limits(cfg)?;
        let (fourcc, level) = match (cfg.codec, cfg.profile) {
            (VideoCodec::H264, None | Some(Profile::High)) => {
                (*b"avc1", ProfileLevel::H264High(export.map(|(idc, _)| idc)))
            }
            (VideoCodec::Hevc, None | Some(Profile::Main)) => (*b"hvc1", ProfileLevel::HevcMain),
            (VideoCodec::Hevc, Some(Profile::Main10)) => (*b"hvc1", ProfileLevel::HevcMain10),
            _ => return Err(unavailable(&codec, "encode")),
        };
        let (w, h) = (cfg.size.width, cfg.size.height);
        if w < 16 || h < 16 || w > 8192 || h > 8192 {
            return Err(failed(
                "cannot encode a picture of this size",
                json!({ "reason": "size", "size": [w, h] }),
            ));
        }
        let (num, den) = (cfg.rate.num(), cfg.rate.den());
        let timescale = i32::try_from(num).ok().filter(|&n| n > 0 && den > 0);
        let Some(timescale) = timescale else {
            return Err(refused("cannot encode at this frame rate", "rate"));
        };
        let deep = level == ProfileLevel::HevcMain10;
        let full = cfg.colour.range == Range::Full;
        let pixel_format = match (deep, full) {
            (false, false) => NV12_VIDEO,
            (false, true) => NV12_FULL,
            (true, false) => P010_VIDEO,
            (true, true) => P010_FULL,
        };
        let c = VtCompressor::new(
            w as usize,
            h as usize,
            u32::from_be_bytes(fourcc),
            pixel_format,
            hardware,
        )
        .map_err(|status| {
            if NO_ENCODER.contains(&status) {
                // `registry::unavailable`'s details (`codec`, `direction`, `os`) kept.
                let mut e = unavailable(&codec, "encode");
                if let Some(d) = e.details.as_object_mut() {
                    d.insert("backend".into(), json!(BACKEND.0));
                    d.insert("status".into(), json!(status));
                }
                return e;
            }
            status_failed("could not start an encoder", status, None)
        })?;
        let interval = cfg.gop.interval();
        let fps = num as f64 / den as f64;
        let mut props = vec![
            Prop::RealTime(false),
            Prop::ProfileLevel(level),
            Prop::AllowFrameReordering(cfg.gop.b_frames),
            Prop::AllowTemporalCompression(!cfg.gop.intra_only),
            Prop::MaxKeyFrameInterval(i64::from(interval)),
            Prop::MaxKeyFrameIntervalDuration(f64::from(interval) / fps),
            Prop::ExpectedFrameRate(fps),
            Prop::Colour(vui(&cfg.colour)),
        ];
        if cfg.codec == VideoCodec::Hevc {
            props.push(Prop::AllowOpenGop(!cfg.gop.closed));
        }
        if let Some((_, limit)) = export {
            props.push(Prop::DataRateLimits(limit));
        }
        match cfg.rc {
            RateControl::Vbr { bps } => props.push(Prop::AverageBitRate(i64::from(bps))),
            RateControl::Crf(q) => props.push(Prop::Quality(quality(q))),
            RateControl::Cqp(q) => props.extend([
                Prop::MinFrameQp(i64::from(q)),
                Prop::MaxFrameQp(i64::from(q)),
            ]),
        }
        for p in props {
            c.set(p).map_err(|(property, status)| {
                failed(
                    "refused the configuration",
                    json!({ "reason": "property", "property": property, "status": status }),
                )
            })?;
        }
        let mut enc = VtEncoder {
            c,
            hw: None,
            size: cfg.size,
            deep,
            tick: (den, timescale),
            reorder: cfg.gop.b_frames,
            config: CodecConfig::Other { fourcc },
            atom: Vec::new(),
            seq: 0,
            pts: HashMap::new(),
            out: VecDeque::new(),
        };
        enc.prime(cfg.codec)?;
        // After a frame: the encoder is chosen by then.
        enc.hw = enc.c.hardware();
        if !hardware && enc.hw != Some(false) {
            return Err(refused(
                "gave a hardware session where software was asked for",
                "hardwareSession",
            ));
        }
        Ok(enc)
    }

    /// Encodes the grey primer and keeps its configuration record (module docs).
    fn prime(&mut self, codec: VideoCodec) -> Result<(), CoreError> {
        let image = self.picture()?;
        image
            .write(|planes| {
                for p in planes.iter_mut() {
                    grey(p, self.deep);
                }
            })
            .map_err(|s| status_failed("could not fill a picture", s, None))?;
        self.c
            .encode(&image, (0, self.tick.1), self.tick, true, PRIMER)
            .map_err(|s| status_failed("could not encode its first picture", s, None))?;
        self.seq = 1;
        self.c
            .complete(Some((0, self.tick.1)))
            .map_err(|s| status_failed("could not encode its first picture", s, None))?;
        let got = self.c.take();
        let primer = got.iter().find(|e| e.tag == PRIMER);
        let Some(atom) = primer
            .filter(|e| e.status == 0)
            .and_then(|e| e.config.clone())
        else {
            let status = primer.map_or(0, |e| e.status);
            return Err(failed(
                "gave no stream configuration",
                json!({ "reason": "noConfig", "status": status }),
            ));
        };
        self.config = match codec {
            VideoCodec::Hevc => CodecConfig::Hevc { hvcc: atom.clone() },
            _ => CodecConfig::Avc { avcc: atom.clone() },
        };
        self.atom = atom;
        Ok(())
    }

    fn picture(&self) -> Result<Image, CoreError> {
        self.c
            .picture()
            .map_err(|s| status_failed("could not make a picture", s, None))
    }

    /// Moves what the session produced into the packet queue.
    fn collect(&mut self) -> Result<(), CoreError> {
        for e in self.c.take() {
            if e.tag == PRIMER {
                continue;
            }
            let pts = self.pts.remove(&e.tag);
            let packet = self.packet(e, pts)?;
            self.out.push_back(packet);
        }
        Ok(())
    }

    fn packet(&self, e: Encoded, pts: Option<i64>) -> Result<EncodedPacket, CoreError> {
        let Some(pts) = pts else {
            return Err(failed(
                "gave a sample for no picture",
                json!({ "reason": "unknownFrame" }),
            ));
        };
        if e.status != 0 {
            return Err(status_failed(
                "could not encode a frame",
                e.status,
                Some(pts),
            ));
        }
        if e.unreadable {
            return Err(failed(
                "gave a sample whose bytes could not be read",
                json!({ "reason": "unreadable", "frame": pts }),
            ));
        }
        if e.dropped {
            return Err(failed(
                "dropped a frame",
                json!({ "reason": "dropped", "frame": pts }),
            ));
        }
        if e.config.as_ref().is_some_and(|a| *a != self.atom) {
            return Err(failed(
                "changed its stream configuration mid-stream",
                json!({ "reason": "configChanged", "frame": pts }),
            ));
        }
        let dts = match e.dts {
            // A decode time in ticks of the session's timeline (picture `tag` at `tag` ticks),
            // as frames back from `pts`: in `pts`'s units only when `pts` counts frames (module
            // docs; reordering is for test fixtures only).
            Some((v, ts)) if self.reorder && ts > 0 => {
                let ticks = (v as i128 * i128::from(self.tick.1))
                    .div_euclid(i128::from(ts) * i128::from(self.tick.0));
                pts - (e.tag as i64 - ticks as i64)
            }
            _ => pts,
        };
        Ok(EncodedPacket {
            data: e.data,
            pts,
            dts,
            keyframe: e.key,
        })
    }
}

/// Fills a plane with mid grey (`deep`: 16-bit samples).
fn grey(p: &mut PlaneMut<'_>, deep: bool) {
    if deep {
        for s in p.data.as_chunks_mut::<2>().0.iter_mut() {
            s.copy_from_slice(&0x8000u16.to_le_bytes());
        }
    } else {
        p.data.fill(128);
    }
}

/// Copies `f` into the locked planes of a NV12 (or, `deep`, P010) picture: same-depth rows
/// straight, I420's chroma interleaved, 8-bit samples widened into the top bits and 10-bit ones
/// narrowed to their top byte.
fn fill(dst: &mut [PlaneMut<'_>], f: &RawFrame, deep: bool) -> Result<(), &'static str> {
    let (w, h) = (f.size.width as usize, f.size.height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let [y, a, b] = &f.planes;
    let src_deep = match f.format {
        PixelFormat::Nv12 | PixelFormat::I420 => false,
        PixelFormat::P010 => true,
        _ => return Err("the encoder takes NV12, I420 or P010 pictures"),
    };
    let (sb, db) = (1 + src_deep as usize, 1 + deep as usize);
    let fits = |p: &crate::frame::Plane, rows: usize, bytes: usize| {
        rows == 0 || p.data.len() >= (rows - 1) * p.stride + bytes
    };
    let planar = f.format == PixelFormat::I420;
    let chroma_ok = if planar {
        fits(a, ch, cw) && fits(b, ch, cw)
    } else {
        fits(a, ch, 2 * cw * sb)
    };
    if dst.len() != 2 || !fits(y, h, w * sb) || !chroma_ok {
        return Err("the picture's planes are smaller than its size");
    }
    if dst[0].height < h
        || dst[1].height < ch
        || dst[0].stride < w * db
        || dst[1].stride < 2 * cw * db
    {
        return Err("the encoder's picture is smaller than the frame");
    }
    let put = |out: &mut [u8], src: &[u8]| {
        if sb == db {
            out[..src.len()].copy_from_slice(src);
        } else if deep {
            for (o, &v) in out.as_chunks_mut::<2>().0.iter_mut().zip(src) {
                o.copy_from_slice(&[0, v]);
            }
        } else {
            for (o, s) in out.iter_mut().zip(src.as_chunks::<2>().0) {
                *o = s[1];
            }
        }
    };
    let (luma, chroma) = dst.split_at_mut(1);
    let (luma, chroma) = (&mut luma[0], &mut chroma[0]);
    for r in 0..h {
        let src = &y.data[r * y.stride..r * y.stride + w * sb];
        put(&mut luma.data[r * luma.stride..], src);
    }
    let mut pairs = vec![0u8; 2 * cw];
    for r in 0..ch {
        let out = &mut chroma.data[r * chroma.stride..];
        if planar {
            let (u, v) = (&a.data[r * a.stride..], &b.data[r * b.stride..]);
            for x in 0..cw {
                pairs[2 * x] = u[x];
                pairs[2 * x + 1] = v[x];
            }
            put(out, &pairs);
        } else {
            put(out, &a.data[r * a.stride..r * a.stride + 2 * cw * sb]);
        }
    }
    Ok(())
}

impl VideoEncoder for VtEncoder {
    fn send(&mut self, frame: &RawFrame, pts: i64, force_key: bool) -> Result<(), CoreError> {
        if frame.size != self.size {
            return Err(failed(
                "takes pictures of its configured size only",
                json!({ "reason": "frame", "size": [frame.size.width, frame.size.height] }),
            ));
        }
        let image = self.picture()?;
        let deep = self.deep;
        image
            .write(|planes| fill(planes, frame, deep))
            .map_err(|s| status_failed("could not fill a picture", s, Some(pts)))?
            .map_err(|why| failed(why, json!({ "reason": "frame", "frame": pts })))?;
        let tag = self.seq;
        // The first real picture follows the dropped primer: it must start the stream.
        let key = force_key || tag == 1;
        let at = (tag as i64 * self.tick.0, self.tick.1);
        self.c
            .encode(&image, at, self.tick, key, tag)
            .map_err(|s| status_failed("could not encode a frame", s, Some(pts)))?;
        self.pts.insert(tag, pts);
        self.seq += 1;
        self.collect()
    }

    fn receive(&mut self) -> Result<Option<EncodedPacket>, CoreError> {
        if self.out.is_empty() {
            self.collect()?;
        }
        Ok(self.out.pop_front())
    }

    fn finish(&mut self) -> Result<(), CoreError> {
        self.c
            .complete(None)
            .map_err(|s| status_failed("could not finish the stream", s, None))?;
        self.collect()
    }

    fn config(&self) -> CodecConfig {
        self.config.clone()
    }

    fn hardware(&self) -> Option<bool> {
        self.hw
    }
}
