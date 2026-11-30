//! Fake decoders and encoders (plan 6B-1 Task 3): correct, hanging, stalling, failing and
//! corrupt, under the names and classes of `fin_media::backend::BACKENDS`.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fin_container::CodecConfig;
use fin_core::CoreError;
use fin_media::backend::BackendEntry;
use fin_media::jobs::Profile;
use fin_media::{ColourTags, PixelFormat, Size, VideoCodec};
use serde_json::json;

use crate::config::{AdapterBinding, DecoderConfig, EncoderConfig, StreamDesc};
use crate::frame::{DecodedFrame, EncodedPacket, Plane, RawFrame};
use crate::registry::{DecoderBackend, EncoderBackend, OpenToken, entry};
use crate::traits::{BackendId, VideoDecoder, VideoEncoder};

/// Blocks the calling thread for good (a stalled hardware session).
fn block_forever() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeBehaviour {
    Correct,
    /// `open` fails.
    FailOpen,
    /// Every packet is `DECODE_FAILED`.
    Corrupt,
    /// `send` blocks for good (a wedged hardware decoder).
    Hang,
    /// `send` of packet `n` (0-based, per session) and later blocks for good.
    HangAfter(u32),
    /// `send` of packet `n` (0-based, per session) fails `GPU_UNAVAILABLE {reason:
    /// deviceRemoved}` (6B-2 Decision 9).
    RemovedAfter(u32),
    /// `send` of packet `n` (0-based, per session) fails `GPU_UNAVAILABLE {reason: stalled}`
    /// (the backend's own wait on the GPU ran out, 6B-2 Task 12).
    StalledAfter(u32),
}

/// A decoder backend named after a `BACKENDS` entry.
pub struct FakeDecoderBackend {
    pub name: &'static str,
    pub hw: bool,
    pub codecs: Vec<VideoCodec>,
    /// The deepest bit depth it decodes.
    pub max_depth: u8,
    pub behaviour: DecodeBehaviour,
    /// Sessions opened.
    pub opened: AtomicU32,
    /// Every `send`: the thread's name and the packet's pts, over all sessions.
    pub sent: Arc<Mutex<Vec<(String, i64)>>>,
}

impl FakeDecoderBackend {
    pub fn new(name: &'static str, hw: bool, codecs: &[VideoCodec]) -> FakeDecoderBackend {
        FakeDecoderBackend {
            name,
            hw,
            codecs: codecs.to_vec(),
            max_depth: 10,
            behaviour: DecodeBehaviour::Correct,
            opened: AtomicU32::new(0),
            sent: Arc::default(),
        }
    }

    pub fn behaving(mut self, b: DecodeBehaviour) -> Self {
        self.behaviour = b;
        self
    }

    pub fn max_depth(mut self, d: u8) -> Self {
        self.max_depth = d;
        self
    }

    pub fn arc(self) -> Arc<FakeDecoderBackend> {
        Arc::new(self)
    }
}

impl DecoderBackend for FakeDecoderBackend {
    fn entry(&self) -> &'static BackendEntry {
        entry(self.name)
    }

    fn hw(&self) -> bool {
        self.hw
    }

    fn decodes(&self, s: &StreamDesc) -> bool {
        self.codecs.contains(&s.codec) && s.bit_depth <= self.max_depth
    }

    fn open(&self, _cfg: &DecoderConfig) -> Result<Box<dyn VideoDecoder>, CoreError> {
        if self.behaviour == DecodeBehaviour::FailOpen {
            return Err(
                CoreError::new("DECODE_FAILED", "the fake decoder did not open")
                    .with_details(json!({ "backend": self.name })),
            );
        }
        self.opened.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(FakeDecoder {
            name: self.name,
            hw: self.hw,
            behaviour: self.behaviour,
            packets: 0,
            sent: self.sent.clone(),
            queue: VecDeque::new(),
        }))
    }
}

struct FakeDecoder {
    name: &'static str,
    hw: bool,
    behaviour: DecodeBehaviour,
    /// Packets sent to this session.
    packets: u32,
    sent: Arc<Mutex<Vec<(String, i64)>>>,
    queue: VecDeque<i64>,
}

impl VideoDecoder for FakeDecoder {
    fn send(&mut self, data: &[u8], pts: i64) -> Result<(), CoreError> {
        let n = self.packets;
        self.packets += 1;
        let thread = std::thread::current().name().unwrap_or("?").to_owned();
        self.sent
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((thread, pts));
        match self.behaviour {
            DecodeBehaviour::Hang => block_forever(),
            DecodeBehaviour::HangAfter(k) if n >= k => block_forever(),
            DecodeBehaviour::RemovedAfter(k) if n >= k => {
                return Err(crate::session_decode::device_removed(self.name));
            }
            DecodeBehaviour::StalledAfter(k) if n >= k => {
                let waited = Duration::from_millis(1000);
                return Err(crate::session_decode::stalled(self.name, waited));
            }
            DecodeBehaviour::Corrupt => {
                return Err(CoreError::new("DECODE_FAILED", "corrupt sample")
                    .with_details(json!({ "backend": self.name })));
            }
            _ => {}
        }
        // A packet starting with `H` is a hidden frame: decoded, never shown.
        if data.first() != Some(&b'H') {
            self.queue.push_back(pts);
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<Option<DecodedFrame>, CoreError> {
        Ok(self.queue.pop_front().map(|pts| {
            let plane = |w: u32, h: u32| Plane {
                data: vec![128; (w * h) as usize],
                stride: w as usize,
                width: w,
                height: h,
            };
            DecodedFrame {
                pts,
                format: PixelFormat::I420,
                size: Size::new(16, 16),
                planes: [plane(16, 16), plane(8, 8), plane(8, 8)],
                colour: ColourTags::BT709,
                hw: self.hw,
                tone_mapped: None,
            }
        }))
    }

    fn finish(&mut self) -> Result<(), CoreError> {
        Ok(())
    }

    fn flush(&mut self) -> Result<(), CoreError> {
        self.queue.clear();
        Ok(())
    }

    fn backend(&self) -> BackendId {
        BackendId(self.name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeBehaviour {
    /// One packet per frame, at once.
    Correct,
    /// `send` of frame `n` (0-based) and later blocks for good.
    HangAfter(u32),
    /// `send` of frame `n` (0-based) fails (`ENCODE_FAILED`).
    FailAfter(u32),
    /// Frames from `n` on are accepted but never produce a packet; `finish` blocks for good.
    StallAfter(u32),
    /// `open` fails.
    FailOpen,
    /// `open` blocks for good.
    HangOpen,
    /// Frames come out in B-frame order, two by two: frame `2k + 1` (dts `2k`) before frame
    /// `2k` (dts `2k + 1`); an odd last frame at `finish`.
    Reorder,
    /// Each `send` takes this many milliseconds, then one packet comes out.
    Slow(u32),
}

/// An H.264 stream a fake encoder gives instead of its pts packets (6E Task 33's level check,
/// tested through the mux): an `avcC` record of `profile_idc` and `level_idc` (4-byte NAL
/// lengths, one progressive SPS and one PPS), and packet `n` of `sizes[n]` bytes (the last size
/// for every later packet, at least 13): one slice NAL unit after its 4-byte length, its header
/// byte (IDR or not) then its pts. With `in_band` (6E Task 35, as Media Foundation's encoders
/// give them), each keyframe (the first, and each the caller forces) carries the record's SPS
/// and PPS before its slice, each after its own length.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct H264Script {
    pub profile_idc: u8,
    pub level_idc: u8,
    pub sizes: Vec<usize>,
    pub in_band: bool,
}

impl H264Script {
    /// A minimal `avcC` record (ISO/IEC 14496-15 §5.3.3.1) with one SPS and one PPS of its
    /// profile and level, as a muxer takes it.
    fn avcc(&self) -> Vec<u8> {
        let (sps, pps) = self.sets();
        let mut a = vec![1, self.profile_idc, 0, self.level_idc, 0xff, 0xe1];
        a.extend((sps.len() as u16).to_be_bytes());
        a.extend(sps);
        a.push(1);
        a.extend((pps.len() as u16).to_be_bytes());
        a.extend(pps);
        // High profiles carry the chroma format and bit depths after the sets.
        if self.profile_idc >= 100 {
            a.extend([0xfd, 0xf8, 0xf8, 0]);
        }
        a
    }

    /// Its SPS and PPS NAL units.
    fn sets(&self) -> (Vec<u8>, Vec<u8>) {
        // ITU-T H.264 7.3.2.1.1 after `level_idc`: `seq_parameter_set_id` 0, for the High
        // profiles 4:2:0 at 8 bits without scaling matrices, then `log2_max_frame_num_minus4` 0,
        // `pic_order_cnt_type` 2, one reference frame, no gaps, one macroblock each way,
        // `frame_mbs_only_flag` 1, `direct_8x8_inference_flag` 1, no cropping, no VUI.
        let high = [100, 110, 122, 244, 44].contains(&self.profile_idc);
        let rest: &[u8] = if high {
            &[0xac, 0xb4, 0xf2]
        } else {
            &[0xda, 0x79]
        };
        let mut sps = vec![0x67, self.profile_idc, 0, self.level_idc];
        sps.extend(rest);
        (sps, vec![0x68, 0xee, 0x3c, 0x80])
    }

    /// Packet `n`'s bytes for frame `pts` (the struct's docs).
    fn packet(&self, n: usize, pts: i64, key: bool) -> Vec<u8> {
        let size = (self.sizes.get(n).or(self.sizes.last()))
            .copied()
            .unwrap_or(8);
        let size = size.max(13);
        let mut data = Vec::new();
        if self.in_band && key {
            let (sps, pps) = self.sets();
            for set in [sps, pps] {
                data.extend((set.len() as u32).to_be_bytes());
                data.extend(set);
            }
        }
        data.extend(((size - 4) as u32).to_be_bytes());
        data.push(if key { 0x65 } else { 0x41 });
        data.extend(pts.to_le_bytes());
        data.resize(data.len() + size - 13, 0);
        data
    }
}

/// An encoder backend named after a `BACKENDS` entry. Its packets carry the frame's pts as
/// their bytes, so a test can check that every frame came out.
pub struct FakeEncoderBackend {
    pub name: &'static str,
    pub hw: bool,
    pub codecs: Vec<VideoCodec>,
    pub behaviour: EncodeBehaviour,
    /// What an open session says of its hardware (`VideoEncoder::hardware`): its `hw` by
    /// default, as Media Foundation's and VideoToolbox's sessions say; `None` for one that
    /// says nothing ([`Self::reporting_hw`]).
    pub session_hw: Option<bool>,
    /// Sessions opened.
    pub opened: AtomicU32,
    /// Frames its sessions were sent, all told.
    pub frames: Arc<AtomicU32>,
    /// Sessions open now, and how many may be (`open` fails past it; `None`: no limit).
    pub live: Arc<AtomicU32>,
    pub session_limit: Option<u32>,
    /// Whether an intra-only config makes every packet a keyframe (else only the first is).
    pub intra: bool,
    /// How a session of an intra-only config behaves (`None`: as [`Self::behaviour`]).
    pub intra_behaviour: Option<EncodeBehaviour>,
    /// How long dropping a session takes before its slot is free again (a hardware session
    /// torn down slowly).
    pub release: Duration,
    /// The GPU it is bound to (`EncoderBackend::adapter`).
    pub adapter: Option<AdapterBinding>,
    /// Its software-held variant (`EncoderBackend::software`; `None`: it has none).
    pub held: Option<Arc<FakeEncoderBackend>>,
    /// The H.264 stream its sessions give ([`Self::scripting`]; `None`: pts packets).
    pub script: Option<Arc<H264Script>>,
    /// Sessions still to hang at their first frame ([`Self::hanging_first`]).
    pub hang_first: AtomicU32,
    /// Sessions still to open, if limited ([`Self::opening_at_most`]).
    pub opens_left: Option<AtomicU32>,
}

impl FakeEncoderBackend {
    pub fn new(name: &'static str, hw: bool, codecs: &[VideoCodec]) -> FakeEncoderBackend {
        FakeEncoderBackend {
            name,
            hw,
            codecs: codecs.to_vec(),
            behaviour: EncodeBehaviour::Correct,
            session_hw: Some(hw),
            opened: AtomicU32::new(0),
            frames: Arc::new(AtomicU32::new(0)),
            live: Arc::new(AtomicU32::new(0)),
            session_limit: None,
            intra: false,
            intra_behaviour: None,
            release: Duration::ZERO,
            adapter: None,
            held: None,
            script: None,
            hang_first: AtomicU32::new(0),
            opens_left: None,
        }
    }

    /// Only `n` more sessions ever open: another process takes the encoder's sessions after.
    pub fn opening_at_most(mut self, n: u32) -> Self {
        self.opens_left = Some(AtomicU32::new(n));
        self
    }

    /// Its next `n` sessions hang at their first frame, the later ones behave (an encoder a
    /// busy machine starves for a while, #1018).
    pub fn hanging_first(self, n: u32) -> Self {
        self.hang_first.store(n, Ordering::SeqCst);
        self
    }

    /// Its sessions give `script`'s H.264 stream.
    pub fn scripting(mut self, script: H264Script) -> Self {
        self.script = Some(Arc::new(script));
        self
    }

    /// Bound to `adapter` (a hardware encoder of one GPU).
    pub fn on_adapter(mut self, adapter: AdapterBinding) -> Self {
        self.adapter = Some(adapter);
        self
    }

    /// Its software-held variant is `held` (as VideoToolbox's with hardware disabled); see
    /// [`Self::held_to_software`] for the usual one.
    pub fn with_software(mut self, held: FakeEncoderBackend) -> Self {
        self.held = Some(Arc::new(held));
        self
    }

    /// Its software-held variant: the same name and codecs, `hw()` false, sessions that report
    /// software.
    pub fn held_to_software(self) -> Self {
        let held =
            FakeEncoderBackend::new(self.name, false, &self.codecs).reporting_hw(Some(false));
        self.with_software(held)
    }

    /// Its sessions report `hw` as what they run on (a hardware backend that fell back to
    /// software, say).
    pub fn reporting_hw(mut self, hw: Option<bool>) -> Self {
        self.session_hw = hw;
        self
    }

    pub fn behaving(mut self, b: EncodeBehaviour) -> Self {
        self.behaviour = b;
        self
    }

    /// At most `n` sessions open at once (a hardware encoder's session limit).
    pub fn session_limit(mut self, n: u32) -> Self {
        self.session_limit = Some(n);
        self
    }

    /// An intra-only config makes every packet a keyframe (as VideoToolbox's does).
    pub fn honouring_intra(mut self) -> Self {
        self.intra = true;
        self
    }

    /// Its intra-only sessions behave as `b` (the others as [`Self::behaving`] says).
    pub fn intra_behaving(mut self, b: EncodeBehaviour) -> Self {
        self.intra_behaviour = Some(b);
        self
    }

    /// Dropping a session takes `d` before its slot is free (see [`Self::session_limit`]).
    pub fn slow_release(mut self, d: Duration) -> Self {
        self.release = d;
        self
    }

    pub fn arc(self) -> Arc<FakeEncoderBackend> {
        Arc::new(self)
    }
}

impl EncoderBackend for FakeEncoderBackend {
    fn entry(&self) -> &'static BackendEntry {
        entry(self.name)
    }

    fn hw(&self) -> bool {
        self.hw
    }

    fn adapter(&self) -> Option<AdapterBinding> {
        self.adapter
    }

    fn encodes(&self, codec: VideoCodec, _profile: Option<Profile>) -> bool {
        self.codecs.contains(&codec)
    }

    fn software(&self) -> Option<Arc<dyn EncoderBackend>> {
        self.held.clone().map(|h| h as Arc<dyn EncoderBackend>)
    }

    fn open(&self, cfg: &EncoderConfig, _: OpenToken) -> Result<Box<dyn VideoEncoder>, CoreError> {
        if self.behaviour == EncodeBehaviour::HangOpen {
            block_forever();
        }
        let taken = (self.opens_left.as_ref()).is_some_and(|n| {
            n.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                .is_err()
        });
        if self.behaviour == EncodeBehaviour::FailOpen || taken {
            return Err(
                CoreError::new("ENCODE_FAILED", "the fake encoder did not open")
                    .with_details(json!({ "backend": self.name })),
            );
        }
        if let Some(n) = self.session_limit
            && self
                .live
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |l| {
                    (l < n).then_some(l + 1)
                })
                .is_err()
        {
            return Err(
                CoreError::new("ENCODE_FAILED", "the fake encoder has no session left")
                    .with_details(json!({ "backend": self.name })),
            );
        }
        self.opened.fetch_add(1, Ordering::SeqCst);
        let intra = cfg.gop.intra_only;
        let starved = (self.hang_first)
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok();
        let behaviour = (self.intra_behaviour.filter(|_| intra)).unwrap_or(self.behaviour);
        Ok(Box::new(FakeEncoder {
            behaviour: if starved {
                EncodeBehaviour::HangAfter(0)
            } else {
                behaviour
            },
            hw: self.session_hw,
            sent: 0,
            frames: self.frames.clone(),
            out: VecDeque::new(),
            live: self.session_limit.map(|_| self.live.clone()),
            all_key: self.intra && intra,
            release: self.release,
            held: None,
            script: self.script.clone(),
        }))
    }
}

struct FakeEncoder {
    behaviour: EncodeBehaviour,
    hw: Option<bool>,
    sent: u32,
    frames: Arc<AtomicU32>,
    out: VecDeque<EncodedPacket>,
    /// Released when the session ends (a limited backend's count).
    live: Option<Arc<AtomicU32>>,
    /// Every packet a keyframe (an intra-only config of a backend honouring it).
    all_key: bool,
    release: Duration,
    /// `Reorder`'s even frame, waiting for the odd one.
    held: Option<EncodedPacket>,
    script: Option<Arc<H264Script>>,
}

impl Drop for FakeEncoder {
    fn drop(&mut self) {
        if let Some(l) = &self.live {
            std::thread::sleep(self.release);
            l.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

impl VideoEncoder for FakeEncoder {
    fn send(&mut self, _frame: &RawFrame, pts: i64, force_key: bool) -> Result<(), CoreError> {
        let n = self.sent;
        self.sent += 1;
        self.frames.fetch_add(1, Ordering::SeqCst);
        let mut data = pts.to_le_bytes().to_vec();
        let mut keyframe = n == 0 || self.all_key;
        if let Some(s) = &self.script {
            keyframe |= s.in_band && force_key;
            data = s.packet(n as usize, pts, keyframe);
        }
        let packet = EncodedPacket {
            data,
            pts,
            dts: pts,
            keyframe,
        };
        match self.behaviour {
            EncodeBehaviour::HangAfter(k) if n >= k => block_forever(),
            EncodeBehaviour::FailAfter(k) if n >= k => {
                return Err(CoreError::new("ENCODE_FAILED", "the fake encoder failed"));
            }
            EncodeBehaviour::StallAfter(k) if n >= k => {}
            EncodeBehaviour::Reorder => match self.held.take() {
                None => self.held = Some(packet),
                Some(b) => {
                    let (dts_p, dts_b) = (b.pts, packet.pts);
                    self.out.push_back(EncodedPacket {
                        dts: dts_p,
                        ..packet
                    });
                    self.out.push_back(EncodedPacket { dts: dts_b, ..b });
                }
            },
            EncodeBehaviour::Slow(ms) => {
                std::thread::sleep(Duration::from_millis(u64::from(ms)));
                self.out.push_back(packet);
            }
            _ => self.out.push_back(packet),
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<Option<EncodedPacket>, CoreError> {
        Ok(self.out.pop_front())
    }

    fn finish(&mut self) -> Result<(), CoreError> {
        if matches!(self.behaviour, EncodeBehaviour::StallAfter(k) if self.sent > k) {
            block_forever();
        }
        self.out.extend(self.held.take());
        Ok(())
    }

    fn config(&self) -> CodecConfig {
        match &self.script {
            Some(s) => CodecConfig::Avc { avcc: s.avcc() },
            None => CodecConfig::Other { fourcc: *b"fake" },
        }
    }

    fn hardware(&self) -> Option<bool> {
        self.hw
    }
}
