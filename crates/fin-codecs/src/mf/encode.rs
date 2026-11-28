//! Media Foundation H.264 encode (plan 6B-1 Task 7, Decisions 3, 5, 8, 20; 6E Task 33): a GPU
//! vendor's hardware encoder MFT of the compositor's adapter (`mf-hw`, class `gpu`), Microsoft's
//! AVC DX12 encoder MFT on that adapter (`mf-dx12`, class `gpu`, vendor `VEN_1414`: 6B-1 OD2)
//! and Microsoft's software H.264 encoder MFT (`mf-ms`, class `os`). Proxies take them in that
//! order; an export takes a hardware one only once it passed the machine's quality check (OD4:
//! the chooser and the worker decide, the policy allows it). One of the two files that may name
//! `CLSID_MSH264EncoderMFT`, the video encoder category and the encoder properties
//! (`check-encoder-call-sites`); [`MfEncoder`] is reached only through `open_encoder` (an
//! `OpenToken`).
//!
//! - **Level and peak** (6E Task 33, Task 3's note on MaxBR): an export's or a QA render's VBR
//!   H.264 signals the level the export derives (`fit::h264_level` of its size, rate and
//!   bitrate, ITU-T H.264 Table A-1) in its output type, and is peak-constrained at
//!   `fit::h264_peak` (1.5 × the average, never past the level's MaxBR) through a buffer of one
//!   second at that rate, so within the level's MaxCPB too (`codecapi::configure`). An MFT that
//!   refuses either fails the open (the next candidate opens). Proxies keep the MFT's own level
//!   and unconstrained VBR.
//! - **Types:** the output type (H.264, size, rate, mean bitrate, profile, colour) before the
//!   input type (NV12), the properties before both (`codecapi::configure`: GOP, no B-frames but
//!   in test fixtures, rate control).
//! - **`avcC` before the first frame** (the proxy pipeline muxes `config()` first): from the
//!   output type's sequence header (`MF_MT_MPEG_SEQUENCE_HEADER`), which every MFT measured
//!   sets once the types are (AMD's on the RX 9070 XT only without a device of ours); an MFT
//!   that gives none is `ENCODE_FAILED {reason: noConfig}` (the next candidate opens). Every
//!   in-band set must be the record's (`configChanged` otherwise).
//! - **Times:** pictures go in at 100 ns times of the configured rate with their durations
//!   (Microsoft's MFT refuses a sample without one), and each packet gets back the pts its
//!   picture was sent with; an MFT that moves its output times (Microsoft's, one frame later
//!   with B-frames) is matched by the first packet's shift.
//! - **Samples out** as MP4 keeps them: 4-byte NAL lengths, no AUD/SPS/PPS (`avc::sample`);
//!   keyframe from `MFSampleExtension_CleanPoint` or an IDR slice; with B-frames (test
//!   fixtures, Microsoft's MFT only) the decode time from `MFSampleExtension_DecodeTimestamp`.
//! - **Async MFTs** (the hardware ones) are unlocked and driven by their events: a picture goes in
//!   on `METransformNeedInput`, a packet comes out on `METransformHaveOutput`, the end on
//!   `METransformDrainComplete`. A hardware MFT that stops answering is the session's
//!   `ENCODER_HUNG` (Task 3): its thread is abandoned and Microsoft's MFT takes over a proxy.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use fin_container::CodecConfig;
use fin_core::CoreError;
use fin_media::VideoCodec;
use fin_media::backend::BackendEntry;
use fin_media::jobs::Profile;
use serde_json::json;
use windows::Win32::Media::MediaFoundation::{
    CLSID_MSH264EncoderMFT, MF_E_TRANSFORM_STREAM_CHANGE, MF_MT_MPEG_SEQUENCE_HEADER,
    MFT_CATEGORY_VIDEO_ENCODER, MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFVideoFormat_H264,
};

use super::encode_types::{input_type, nv12, output_type};
use super::sys::{self, CodecApi, D3d, Event, Hr, Mfplat, Mft, Output, Side};
use super::{Kind, MICROSOFT, avc, codecapi};
use crate::config::{AdapterBinding, EncoderConfig};
use crate::frame::{EncodedPacket, RawFrame};
use crate::probe::guidance::Gap;
use crate::registry::{EncoderBackend, OpenToken, entry};
use crate::traits::VideoEncoder;

mod prime;

#[cfg(feature = "testing")]
pub(crate) use prime::log_sets;

/// 100 ns units a second (Media Foundation's sample times).
const HNS: i128 = 10_000_000;

/// Test hook: a hardware MFT stops producing output once it has a picture
/// (`testing::stall_hardware_encoders`).
static STALL: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "testing")]
pub(crate) fn stall_hardware(on: bool) {
    STALL.store(on, Ordering::SeqCst);
}

/// Test hook: the GPU vendors' hardware MFTs are hidden (`testing::hide_vendor_encoders`).
static HIDE_VENDOR: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "testing")]
pub(crate) fn hide_vendor(on: bool) {
    HIDE_VENDOR.store(on, Ordering::SeqCst);
}

fn failed(backend: &str, reason: &str, hr: Option<Hr>) -> CoreError {
    let mut d = json!({ "backend": backend, "reason": reason });
    if let Some(h) = hr {
        d["hresult"] = json!(h);
    }
    CoreError::new(
        "ENCODE_FAILED",
        format!("Media Foundation could not encode ({reason})"),
    )
    .with_details(d)
}

fn unavailable(backend: &str, gap: Option<Gap>, hr: Option<Hr>) -> CoreError {
    let mut e = crate::registry::unavailable("h264", "encode");
    if let Some(d) = e.details.as_object_mut() {
        d.insert("backend".into(), json!(backend));
        if let Some(h) = hr {
            d.insert("hresult".into(), json!(h));
        }
    }
    match gap {
        Some(g) => {
            let r = crate::probe::guidance::row(g);
            if let Some(d) = e.details.as_object_mut() {
                d.insert("guidance".into(), json!(r.code));
            }
            e.with_fix(r.fix)
        }
        None => e,
    }
}

/// The hardware H.264 encoder MFT of `kind` on the adapter `luid` names (any adapter's when
/// `None`): a GPU vendor's (`Hw`: one that names a vendor other than Microsoft's; none while the
/// hide hook is on) or Microsoft's AVC DX12 one (`Dx12`: vendor `VEN_1414`).
fn hardware_mft(mf: &Mfplat, kind: Kind, luid: Option<u64>) -> Result<Option<sys::Found>, Hr> {
    if kind == Kind::Hw && HIDE_VENDOR.load(Ordering::SeqCst) {
        return Ok(None);
    }
    // The DX12 one is left out by the sorted, filtered enumeration: it comes from the
    // unfiltered one (both of the adapter `luid` names).
    let list = match kind {
        Kind::Dx12 => sys::all_hardware(
            mf,
            &MFT_CATEGORY_VIDEO_ENCODER,
            &MFVideoFormat_H264,
            Side::Output,
            luid,
        ),
        _ => sys::enumerate(
            mf,
            &MFT_CATEGORY_VIDEO_ENCODER,
            &MFVideoFormat_H264,
            Side::Output,
            true,
            false,
            luid,
        ),
    }?;
    let microsoft = |f: &sys::Found| f.vendor == Some(MICROSOFT);
    Ok(list.into_iter().find(|f| {
        f.hardware
            && match kind {
                Kind::Dx12 => microsoft(f),
                _ => !microsoft(f),
            }
    }))
}

/// Whether the `kind` of H.264 encoder MFT is here (cached per process and adapter; the hide
/// hook is read before the cache).
fn available(kind: Kind, luid: Option<u64>) -> bool {
    type Seen = Mutex<Vec<((Kind, Option<u64>), bool)>>;
    static SEEN: OnceLock<Seen> = OnceLock::new();
    if sys::startup().is_err() || (kind == Kind::Hw && HIDE_VENDOR.load(Ordering::SeqCst)) {
        return false;
    }
    let seen = SEEN.get_or_init(|| Mutex::new(Vec::new()));
    if let Some(&(_, b)) =
        (seen.lock().unwrap_or_else(PoisonError::into_inner).iter()).find(|e| e.0 == (kind, luid))
    {
        return b;
    }
    // On a thread of its own, bounded (a stalled driver must not hold `open_encoder`).
    let check = move || {
        let Ok(mf) = sys::startup() else { return false };
        match kind {
            Kind::Ms => Mft::create(&CLSID_MSH264EncoderMFT).is_ok(),
            Kind::Hw | Kind::Dx12 => {
                let luid = luid.or_else(|| sys::adapter(None).ok().map(|a| a.luid));
                hardware_mft(mf, kind, luid).is_ok_and(|f| f.is_some())
            }
        }
    };
    let Some(b) = super::bounded(format!("enc {kind:?} {luid:?}"), check) else {
        return false;
    };
    seen.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(((kind, luid), b));
    b
}

/// A Media Foundation H.264 encoder backend.
pub struct MfEncoderBackend {
    kind: Kind,
    adapter: Option<AdapterBinding>,
}

impl MfEncoderBackend {
    /// Microsoft's H.264 encoder MFT (`mf-ms`, `os`, software).
    pub fn microsoft() -> MfEncoderBackend {
        MfEncoderBackend {
            kind: Kind::Ms,
            adapter: None,
        }
    }

    /// Microsoft's AVC DX12 encoder MFT on `adapter` (`mf-dx12`, `gpu`, 6B-1 OD2).
    pub fn dx12(adapter: Option<AdapterBinding>) -> MfEncoderBackend {
        MfEncoderBackend {
            kind: Kind::Dx12,
            adapter,
        }
    }

    /// The hardware H.264 encoder MFT of `adapter`'s GPU vendor (`mf-hw`, `gpu`).
    pub fn hardware(adapter: Option<AdapterBinding>) -> MfEncoderBackend {
        MfEncoderBackend {
            kind: Kind::Hw,
            adapter,
        }
    }
}

impl EncoderBackend for MfEncoderBackend {
    fn entry(&self) -> &'static BackendEntry {
        entry(self.kind.name())
    }

    fn hw(&self) -> bool {
        self.kind != Kind::Ms
    }

    fn adapter(&self) -> Option<AdapterBinding> {
        self.adapter
    }

    fn encodes(&self, codec: VideoCodec, profile: Option<Profile>) -> bool {
        codec == VideoCodec::H264
            && matches!(
                profile,
                None | Some(Profile::High | Profile::Main | Profile::Baseline)
            )
            && available(self.kind, self.adapter.and_then(|a| a.luid))
    }

    fn open(
        &self,
        cfg: &EncoderConfig,
        _token: OpenToken,
    ) -> Result<Box<dyn VideoEncoder>, CoreError> {
        let mut cfg = cfg.clone();
        cfg.adapter = cfg.adapter.or(self.adapter);
        Ok(Box::new(MfEncoder::open(&cfg, self.kind)?))
    }
}

/// One encoder session.
struct MfEncoder {
    mf: &'static Mfplat,
    kind: Kind,
    mft: Mft,
    api: CodecApi,
    /// The D3D11 device an MFT that needs one was given (dropped after the MFT, which holds its
    /// own reference to the manager).
    _d3d: Option<D3d>,
    width: u32,
    height: u32,
    config: CodecConfig,
    /// The SPS and PPS of the record, for comparing in-band sets with.
    sets: Vec<Vec<u8>>,
    intra_only: bool,
    /// Packets out, in output order.
    queue: VecDeque<EncodedPacket>,
    /// An async MFT's `METransformNeedInput` events not yet answered with a picture.
    need: u32,
    /// Pictures sent: the next one's sample time is `frame_time(sent)`.
    sent: i64,
    /// The rate's frame duration terms (`den / num` seconds).
    rate: (i128, i128),
    /// Picture number → the pts the caller sent it with.
    pts_of: std::collections::HashMap<i64, i64>,
    /// How many frames the MFT moved its output times from the input's (Microsoft's MFT adds
    /// one with B-frames, so no presentation time is before its decode time), from the first
    /// packet (always the first picture's IDR).
    shift: Option<i64>,
    /// A packet that could not be taken (its typed error), reported by the call that read it.
    failed: Option<CoreError>,
    /// Primer pictures sent first (`prime.rs`): their packets are dropped, one sets the record.
    primers: i64,
    /// The next picture is forced to a keyframe (the first after the primer).
    key_next: bool,
}

impl MfEncoder {
    fn open(cfg: &EncoderConfig, kind: Kind) -> Result<MfEncoder, CoreError> {
        let name = kind.name();
        let mf = sys::startup()
            .map_err(|m| unavailable(name, Some(Gap::MediaFeaturePack), Some(m.0)))?;
        if cfg.codec != VideoCodec::H264 {
            return Err(unavailable(name, None, None));
        }
        // The hardware MFT measured (AMD's) makes no B-frames when asked: a B-frame test
        // fixture opens Microsoft's MFT instead (the next candidate). The DX12 one likewise
        // (never measured with them).
        if kind != Kind::Ms && cfg.gop.b_frames {
            return Err(failed(name, "bFrames", None));
        }
        // A hardware MFT and its device on one adapter: the session's, else the default one.
        let luid =
            (cfg.adapter.and_then(|a| a.luid)).or_else(|| sys::adapter(None).ok().map(|a| a.luid));
        let mut mft = match kind {
            Kind::Ms => Mft::create(&CLSID_MSH264EncoderMFT)
                .map_err(|hr| unavailable(name, None, Some(hr)))?,
            Kind::Hw | Kind::Dx12 => {
                let f = hardware_mft(mf, kind, luid)
                    .map_err(|hr| unavailable(name, None, Some(hr)))?
                    .ok_or_else(|| unavailable(name, None, None))?;
                let mut m =
                    Mft::activate(&f.activate).map_err(|hr| failed(name, "open", Some(hr)))?;
                if m.asynchronous() {
                    m.unlock_async()
                        .map_err(|hr| failed(name, "open", Some(hr)))?;
                }
                m
            }
        };
        // A D3D11 device on its adapter first: AMD's (driver 32.0.32029) and the DX12 encoder
        // refuse the type without one (`MF_E_UNSUPPORTED_D3D_TYPE`); pictures stay in memory.
        let d3d = match kind {
            Kind::Ms => None,
            Kind::Hw | Kind::Dx12 => {
                let device = D3d::on(mf, luid).map_err(|h| failed(name, "device", Some(h)))?;
                mft.set_device(&device)
                    .map_err(|h| failed(name, "device", Some(h)))?;
                Some(device)
            }
        };
        let api = mft
            .codec_api()
            .ok_or_else(|| failed(name, "property", None))?;
        let limits = codecapi::export_limits(cfg).map_err(|mut e| {
            e.details["backend"] = json!(name);
            e
        })?;
        codecapi::configure(&api, cfg, limits).map_err(|r| {
            failed(name, "property", Some(r.hr)).with_details(json!({
                "backend": name, "reason": "property", "property": r.property, "hresult": r.hr,
            }))
        })?;
        let out = output_type(mf, cfg, limits.map(|l| l.level))
            .map_err(|hr| failed(name, "type", Some(hr)))?;
        mft.set_output(&out)
            .map_err(|hr| failed(name, "outputType", Some(hr)))?;
        let input = input_type(mf, cfg).map_err(|hr| failed(name, "type", Some(hr)))?;
        mft.set_input(&input)
            .map_err(|hr| failed(name, "inputType", Some(hr)))?;
        mft.refresh_output_info()
            .map_err(|hr| failed(name, "outputType", Some(hr)))?;
        for m in [
            MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
            MFT_MESSAGE_NOTIFY_START_OF_STREAM,
        ] {
            mft.message(m)
                .map_err(|hr| failed(name, "start", Some(hr)))?;
        }
        let header = mft
            .current_output()
            .and_then(|t| t.blob(&MF_MT_MPEG_SEQUENCE_HEADER));
        let mut e = MfEncoder {
            mf,
            kind,
            mft,
            api,
            _d3d: d3d,
            width: cfg.size.width,
            height: cfg.size.height,
            config: CodecConfig::Avc { avcc: Vec::new() },
            sets: Vec::new(),
            intra_only: cfg.gop.intra_only,
            queue: VecDeque::new(),
            need: 0,
            sent: 0,
            rate: (
                i128::from(cfg.rate.num().max(1)),
                i128::from(cfg.rate.den().max(1)),
            ),
            pts_of: std::collections::HashMap::new(),
            failed: None,
            shift: None,
            primers: 0,
            key_next: false,
        };
        // The record from a primer (`prime.rs`) where the header is not the stream's (the DX12
        // encoder's) or missing (AMD's on the RX 9070 XT with a device of ours).
        let (sps, pps) = header.map(|h| avc::parameter_sets(&h)).unwrap_or_default();
        let missing = sps.is_empty() || pps.is_empty();
        if kind == Kind::Dx12 || (kind == Kind::Hw && missing) {
            e.prime()?;
        } else {
            e.adopt(sps, pps)?;
        }
        Ok(e)
    }

    fn name(&self) -> &'static str {
        self.kind.name()
    }

    /// The sample time of picture `k` (100 ns at the configured rate; the encoders want real
    /// times and durations, whatever unit the caller's pts are in).
    fn frame_time(&self, k: i64) -> i64 {
        (i128::from(k) * HNS * self.rate.1 / self.rate.0) as i64
    }

    /// The picture number a sample time is nearest to (the MFTs round times their own way).
    fn frame_of(&self, t: i64) -> i64 {
        let per = HNS * self.rate.1;
        (i128::from(t) * self.rate.0 + per / 2).div_euclid(per) as i64
    }

    fn adopt(&mut self, sps: Vec<Vec<u8>>, pps: Vec<Vec<u8>>) -> Result<(), CoreError> {
        let avcc = avc::avcc(&sps, &pps).ok_or_else(|| failed(self.name(), "noConfig", None))?;
        self.config = CodecConfig::Avc { avcc };
        self.sets = sps.into_iter().chain(pps).collect();
        Ok(())
    }

    /// One packet out of a sample, in MP4 form.
    fn take(
        &mut self,
        s: &windows::Win32::Media::MediaFoundation::IMFSample,
    ) -> Result<(), CoreError> {
        let data = sys::bytes(s).map_err(|hr| failed(self.name(), "frame", Some(hr)))?;
        let time = sys::time(s).ok_or_else(|| failed(self.name(), "unknownFrame", None))?;
        let (body, sets, idr) = avc::sample(&data);
        let at = self.frame_of(time);
        let shift = *self.shift.get_or_insert(at);
        let Some(pts) = self.pts_of.remove(&(at - shift)) else {
            // A time no picture was sent with (the record's details say which).
            return Err(
                failed(self.name(), "unknownFrame", None).with_details(json!({
                    "backend": self.name(), "reason": "unknownFrame", "time": time,
                    "decodeTime": sys::decode_time(s),
                })),
            );
        };
        if at - shift < self.primers {
            return self.primed(&data);
        }
        prime::logged(&sets);
        if !sets.is_empty() && sets.iter().any(|s| !self.sets.contains(s)) {
            return Err(failed(self.name(), "configChanged", None));
        }
        // A reordering encoder's decode time, in frames back from the pts (as VideoToolbox's).
        let back = sys::decode_time(s).map_or(0, |d| at - self.frame_of(d));
        let dts = pts - back;
        self.queue.push_back(EncodedPacket {
            data: body,
            pts,
            dts,
            keyframe: idr || sys::clean_point(s),
        });
        Ok(())
    }

    /// [`Self::take`], its error kept for the caller (`Err(E_ABORT)` stops the read).
    fn keep(&mut self, s: &windows::Win32::Media::MediaFoundation::IMFSample) -> Result<(), Hr> {
        self.take(s).map_err(|e| {
            self.failed.get_or_insert(e);
            windows::Win32::Foundation::E_ABORT.0
        })
    }

    /// The typed error of a failed call: a packet's own when one was kept, else the `HRESULT`'s.
    fn error(&mut self, reason: &str, hr: Hr) -> CoreError {
        self.failed
            .take()
            .unwrap_or_else(|| failed(self.kind.name(), reason, Some(hr)))
    }

    /// The stall hook (`testing::stall_hardware_encoders`): a hardware MFT's session blocks here
    /// for good, as one whose driver stopped answering would (once open: not in its primer).
    fn stall_point(&self) {
        while self.kind != Kind::Ms && !self.sets.is_empty() && STALL.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    /// Reads what the MFT has: a sync MFT's every output; an async MFT's events (`wait`: block
    /// for the next one).
    fn pump(&mut self, wait: bool) -> Result<(), Hr> {
        self.stall_point();
        if !self.mft.is_async() {
            loop {
                match self.mft.output(self.mf)? {
                    Output::Sample(s) => self.keep(&s)?,
                    Output::NeedMore => return Ok(()),
                    Output::StreamChange => return Err(MF_E_TRANSFORM_STREAM_CHANGE.0),
                }
            }
        }
        let mut block = wait;
        while let Some(e) = self.mft.event(block)? {
            block = false;
            match e {
                Event::NeedInput => self.need += 1,
                Event::HaveOutput => match self.mft.output(self.mf)? {
                    Output::Sample(s) => self.keep(&s)?,
                    Output::NeedMore => {}
                    Output::StreamChange => return Err(MF_E_TRANSFORM_STREAM_CHANGE.0),
                },
                Event::DrainComplete | Event::Other(_) => {}
            }
        }
        Ok(())
    }

    /// Sends one picture's NV12 bytes.
    fn feed(&mut self, bytes: &[u8], pts: i64, key: bool) -> Result<(), Hr> {
        sys::startup().map_err(|m| m.0)?;
        if key {
            codecapi::force_key(&self.api).map_err(|r| r.hr)?;
        }
        let (time, next) = (self.frame_time(self.sent), self.frame_time(self.sent + 1));
        self.sent += 1;
        self.pts_of.insert(self.sent - 1, pts);
        let s = sys::input(self.mf, bytes, time, next - time, false)?;
        if self.mft.is_async() {
            while self.need == 0 {
                self.pump(true)?;
            }
            self.need -= 1;
            if !self.mft.input(&s)? {
                return Err(windows::Win32::Foundation::E_UNEXPECTED.0);
            }
            return self.pump(false);
        }
        while !self.mft.input(&s)? {
            self.pump(false)?;
        }
        self.pump(false)
    }
}

impl VideoEncoder for MfEncoder {
    fn send(&mut self, frame: &RawFrame, pts: i64, force_key: bool) -> Result<(), CoreError> {
        let bytes = nv12(frame, self.width, self.height).ok_or_else(|| {
            failed(self.name(), "frame", None)
                .with_details(json!({ "backend": self.name(), "reason": "frame", "format": format!("{:?}", frame.format) }))
        })?;
        let key = force_key || self.intra_only || std::mem::take(&mut self.key_next);
        self.feed(&bytes, pts, key)
            .map_err(|hr| self.error("frame", hr))
    }

    fn receive(&mut self) -> Result<Option<EncodedPacket>, CoreError> {
        if self.queue.is_empty() && self.mft.is_async() {
            sys::startup().map_err(|m| failed(self.name(), "frame", Some(m.0)))?;
            self.pump(false).map_err(|hr| self.error("frame", hr))?;
        }
        Ok(self.queue.pop_front())
    }

    fn finish(&mut self) -> Result<(), CoreError> {
        let name = self.name();
        sys::startup().map_err(|m| failed(name, "finish", Some(m.0)))?;
        for m in [MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_COMMAND_DRAIN] {
            self.mft
                .message(m)
                .map_err(|hr| failed(name, "finish", Some(hr)))?;
        }
        if !self.mft.is_async() {
            return self.pump(false).map_err(|hr| self.error("finish", hr));
        }
        loop {
            self.stall_point();
            match self
                .mft
                .event(true)
                .map_err(|hr| failed(name, "finish", Some(hr)))?
            {
                Some(Event::DrainComplete) | None => return Ok(()),
                Some(Event::HaveOutput) => match self.mft.output(self.mf) {
                    Ok(Output::Sample(s)) => self.take(&s)?,
                    Ok(_) => {}
                    Err(hr) => return Err(failed(name, "finish", Some(hr))),
                },
                Some(Event::NeedInput) => self.need += 1,
                Some(Event::Other(_)) => {}
            }
        }
    }

    fn config(&self) -> CodecConfig {
        self.config.clone()
    }

    fn hardware(&self) -> Option<bool> {
        Some(self.kind != Kind::Ms)
    }
}
