//! What a decoder or an encoder is opened with (plan 6B-1 Task 3).

use std::sync::Arc;
use std::time::Duration;

use fin_container::VideoTrack;
use fin_core::Rational;
use fin_media::backend::EncodePurpose;
use fin_media::jobs::{AdapterId, Profile};
use fin_media::{Chroma, ColourTags, Size, VideoCodec};

use crate::av1::DecodeThreads;

/// The GPU a session is bound to: its numeric ids (what a report records) and, on Windows,
/// its LUID (what `MFT_ENUM_ADAPTER_LUID` and the D3D11 device take). Never serialised: the
/// LUID changes per boot and identifies the machine's adapter set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AdapterBinding {
    pub id: AdapterId,
    pub luid: Option<u64>,
}

/// A stream as backend choice sees it: codec, profile and bit depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamDesc {
    pub codec: VideoCodec,
    pub profile: Option<Profile>,
    pub bit_depth: u8,
    pub chroma: Chroma,
}

impl StreamDesc {
    pub fn of(track: &VideoTrack) -> StreamDesc {
        let p = &track.params;
        StreamDesc {
            codec: p.codec,
            profile: Profile::of(p.codec, p.fourcc, p.profile, p.bit_depth, p.chroma),
            bit_depth: p.bit_depth,
            chroma: p.chroma,
        }
    }
}

/// Opening a decoder for `track` (its `config` record is the decoder's input).
#[derive(Clone, Copy)]
pub struct DecoderConfig<'a> {
    pub track: &'a VideoTrack,
    /// `track` itself when it is shared ([`DecoderConfig::shared`]): a decoder session holds
    /// it instead of copying the track, sample table included (#602). Always the `Arc` of
    /// `track` when set.
    pub shared: Option<&'a Arc<VideoTrack>>,
    pub threads: DecodeThreads,
    /// Pictures of more pixels are `DECODE_FAILED` before the decoder allocates for them.
    pub max_pixels: u32,
    /// The compositor's adapter, which a hardware decoder binds to (arch §27.3).
    pub adapter: Option<AdapterBinding>,
}

/// `shared` prints as whether it is set: it is `track` itself, which would print twice (#627).
impl std::fmt::Debug for DecoderConfig<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DecoderConfig")
            .field("track", &self.track)
            .field("shared", &self.shared.is_some())
            .field("threads", &self.threads)
            .field("max_pixels", &self.max_pixels)
            .field("adapter", &self.adapter)
            .finish()
    }
}

impl<'a> DecoderConfig<'a> {
    /// Default threading, 6A's pixel limit, no adapter.
    pub fn new(track: &'a VideoTrack) -> DecoderConfig<'a> {
        DecoderConfig {
            track,
            shared: None,
            threads: DecodeThreads::default(),
            max_pixels: crate::av1::MAX_PIXELS,
            adapter: None,
        }
    }

    /// [`DecoderConfig::new`] for a shared track, which a decoder session holds rather than
    /// copies.
    pub fn shared(track: &'a Arc<VideoTrack>) -> DecoderConfig<'a> {
        DecoderConfig {
            shared: Some(track),
            ..DecoderConfig::new(track)
        }
    }

    pub fn stream(&self) -> StreamDesc {
        StreamDesc::of(self.track)
    }
}

/// Keyframe placement. No B-frames in anything 6B-1 ships (frame-accurate seeks, Decision 8):
/// only test fixtures set `b_frames`, to give decoders a stream whose decode order differs
/// from its presentation order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gop {
    /// Frames between keyframes (1 with `intra_only`).
    pub key_every_frames: u32,
    /// Closed GOPs: no frame references across a keyframe.
    pub closed: bool,
    /// Every frame a keyframe.
    pub intra_only: bool,
    /// Frame reordering (B-frames). Encoders that cannot reorder ignore it (SVT-AV1's output
    /// is in presentation order either way).
    pub b_frames: bool,
}

impl Gop {
    /// The keyframe interval an encoder is given: 1 when intra-only, else at least 1.
    pub fn interval(&self) -> u32 {
        if self.intra_only {
            1
        } else {
            self.key_every_frames.max(1)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateControl {
    /// Constant quality (SVT-AV1 1…63; hardware encoders map it to their quality scale).
    Crf(u8),
    /// Variable bitrate around `bps`.
    Vbr { bps: u32 },
    /// Constant quantiser.
    Cqp(u8),
}

/// Opening an encoder. There is no `Default`: `purpose` is always written out, since it alone
/// decides which classes may serve it (`fin_media::backend::encoder_allowed`,
/// `scripts/check-encoder-call-sites.mjs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncoderConfig {
    pub codec: VideoCodec,
    pub profile: Option<Profile>,
    pub size: Size,
    /// Frames per second (VFR sources pass their nominal rate).
    pub rate: Rational,
    pub gop: Gop,
    pub rc: RateControl,
    pub purpose: EncodePurpose,
    /// A hardware encoder on this adapter only.
    pub adapter: Option<AdapterBinding>,
    /// The software encoders' speed preset (SVT-AV1 0 slowest … 13 fastest); hardware
    /// encoders ignore it.
    pub preset: Option<u8>,
    /// Software encoders' parallelism; 1 makes SVT-AV1's output depend only on its input.
    /// SVT-AV1 takes it as its level of parallelism (`lp`), clamped to 1 … 6.
    pub threads: u32,
    pub colour: ColourTags,
}

impl EncoderConfig {
    /// How long an encoder that has frames may go without producing a packet before it is
    /// abandoned (plan 6B-1 Decision 20): `max(2 s, 4 frame durations × 30)`, and at least
    /// [`EXPORT_HANG_FLOOR`] for an export or a QA render (6E plan Task 4: a 1080p SVT-AV1
    /// export at a target bitrate can take longer than 4 s for a call on a loaded host, and a
    /// false `ENCODER_HUNG` restarts the whole render). A test fixture's encoder has
    /// [`FIXTURE_HANG_DEADLINE`].
    pub fn hang_deadline(&self) -> Duration {
        if self.purpose == EncodePurpose::TestFixture {
            return FIXTURE_HANG_DEADLINE;
        }
        let (num, den) = (self.rate.num().max(1) as f64, self.rate.den().max(1) as f64);
        let frames = Duration::from_secs_f64(120.0 * den / num);
        let floor = match self.purpose {
            EncodePurpose::Export | EncodePurpose::QaRender => EXPORT_HANG_FLOOR,
            _ => Duration::from_secs(2),
        };
        frames.max(floor)
    }
}

/// The shortest `ENCODER_HUNG` deadline of an export's or a QA render's encoder.
pub const EXPORT_HANG_FLOOR: Duration = Duration::from_secs(30);

/// The `ENCODER_HUNG` deadline of a test fixture's encoder (#982): a fixture is a test's input,
/// not under test, so its watchdog only catches an encoder that is stuck, never a slow call on a
/// loaded host (with the proxy deadline, one SVT-AV1 call past 4 s failed the test that needed
/// the clip). Only fixtures and tests encode for `TestFixture`; every product purpose keeps its
/// own deadline.
pub const FIXTURE_HANG_DEADLINE: Duration = Duration::from_secs(600);

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(rate: Rational, purpose: EncodePurpose) -> EncoderConfig {
        EncoderConfig {
            codec: VideoCodec::Av1,
            profile: None,
            size: Size::new(64, 64),
            rate,
            gop: Gop {
                key_every_frames: 30,
                closed: true,
                intra_only: false,
                b_frames: false,
            },
            rc: RateControl::Vbr { bps: 1_000_000 },
            purpose,
            adapter: None,
            preset: None,
            threads: 1,
            colour: ColourTags::BT709,
        }
    }

    #[test]
    fn exports_wait_longer_for_a_hung_encoder() {
        let r30 = Rational::from_int(30);
        assert_eq!(
            cfg(r30, EncodePurpose::Proxy).hang_deadline(),
            Duration::from_secs(4)
        );
        assert_eq!(
            cfg(Rational::from_int(1000), EncodePurpose::Proxy).hang_deadline(),
            Duration::from_secs(2)
        );
        for p in [EncodePurpose::Export, EncodePurpose::QaRender] {
            assert_eq!(cfg(r30, p).hang_deadline(), EXPORT_HANG_FLOOR);
        }
        // A fixture's encoder is not under test (#982).
        assert_eq!(
            cfg(r30, EncodePurpose::TestFixture).hang_deadline(),
            FIXTURE_HANG_DEADLINE
        );
        // A rate slow enough that 120 frames take longer keeps the frame bound.
        let slow = Rational::new(1, 2).unwrap();
        assert_eq!(
            cfg(slow, EncodePurpose::Export).hang_deadline(),
            Duration::from_secs(240)
        );
    }
}
