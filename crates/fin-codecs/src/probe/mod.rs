//! The capability probe (plan 6B-1 Task 8; Decisions 5, 8, 19, 20; spec §6.2, §14, §17): what
//! this machine decodes and encodes, per codec, profile and bit depth, measured rather than
//! assumed, with guidance for every gap. `media.capabilities` v2 answers it (`fin-workers`
//! adds the GPU and the worker's versions).
//!
//! - **Backends** ([`backends`]): the OS's platform backends before 6A's software pair, the set
//!   every media worker opens decoders and encoders from (VideoToolbox on macOS; Media
//!   Foundation on Windows, of the compositor's adapter: [`backends_on`]; dav1d and SVT-AV1
//!   everywhere).
//! - **Encoders:** each hardware encoder, and each OS software one (Microsoft's H.264 MFT),
//!   encodes a 16-frame 540p test clip ([`CLIP_FRAMES`],
//!   [`CLIP_SIZE`]) for every codec the policy lets it make proxies of, under `ENCODER_HUNG`'s
//!   deadline (its session's); one that does not open, fails or hangs is left out of the
//!   report's encoders and rows and listed in `excluded` (with `gpuDriver` guidance on the
//!   codec's rows). A passing one encodes the clip again intra-only, timed (`intraFps`,
//!   Decision 8; alone, after the clip's session closes, when it takes one session at a
//!   time), and its concurrent sessions are counted up to [`MAX_SESSIONS`]
//!   (`sessionLimit`, which sizes `hwenc`; a failed intra-only session is closed first, a hung
//!   one counts as taken). Our software encoders (SVT-AV1) are listed as they are: no clip,
//!   no speed, no limit.
//! - **Decoders:** a platform decoder (any class but `software`) of an 8-bit 4:2:0 row decodes
//!   a one-frame fixture made in memory (the first frame of a hardware encoder's clip for
//!   H.264; one SVT-AV1 frame for AV1) within [`clip::DECODE_DEADLINE`]; one that fails or
//!   times out is dropped from every row of the codec and listed in `dropped`. The host hands
//!   every media job the report's dropped decoders and excluded encoders
//!   (`fin_media::jobs::BackendAvoid`), and the worker opens from the rest
//!   (`ProbeResult::avoiding`); a worker that keys a job on a decoder class also opens that
//!   class first (`ProbeResult::preferring`).
//!   Rows without a fixture (HEVC, whose only encoder is for test fixtures; 10-bit; VP9;
//!   ProRes) ask the OS (`VTIsHardwareDecodeSupported`; on Windows the adapter's DXVA decoder
//!   profiles). Software decoders (dav1d) are ours
//!   and listed as they are.
//! - **Guidance:** one closed table (`guidance.rs`); the OS-neutral gaps here (HEVC export,
//!   ProRes off macOS, an encoder left out), the OS's own in its module.
//! - **Timeouts** (#1018; spec 6 §26.6, Task 8's status, its *Timeouts* note): a missed
//!   deadline is not evidence of no capability. A clip or a decoder's fixture that
//!   misses its deadline is tried once more within [`RETRY_DEADLINE`] (the probe's alone: a
//!   job's encoder keeps `ENCODER_HUNG`'s) while [`RETRY_BUDGET`] lasts; one that misses that
//!   too, or finds the budget spent, is left out as `hung`, and a row it serves that is left
//!   without another backend says `unknown`, never `none`. The intra-only clip has no retry.
//! - **Provisional reports** ([`Report::provisional`]): a timeout (an encoder's clip or
//!   intra-only clip hung, a decoder's fixture timed out) may be the machine's load rather than
//!   the backend, and so may a session count that opened nothing (the limit then says 1, the
//!   clip's own session), so such a report is not kept: the worker probes again at the next
//!   `media.capabilities`, whose answer says `provisional`, and `finisherd` asks again a bounded
//!   number of times (`apps/finisherd/src/media/caps.ts`). [`probe_with`] reports each backend
//!   tested, so the job's stall timer sees a probe that is still moving.
//!
//! Per OS: `apple.rs` (macOS), `mf.rs` (Windows 11: Media Foundation, plan Tasks 6–8) and
//! `linux.rs` (Linux and any other Unix: Finisher's own software decoders and encoder; Linux
//! hardware decode, VA-API, is issue #18).

mod clip;
pub mod guidance;

#[cfg(target_os = "macos")]
mod apple;
#[cfg(target_os = "macos")]
use apple as os;
#[cfg(windows)]
mod mf;
#[cfg(windows)]
use mf as os;
// Linux, and any other Unix: Finisher's own software (VA-API is issue #18).
#[cfg(not(any(target_os = "macos", windows)))]
mod linux;
#[cfg(not(any(target_os = "macos", windows)))]
use linux as os;

use std::sync::Arc;
use std::time::{Duration, Instant};

use fin_media::backend::{EncodePurpose, VendorClass, encoder_allowed};
use fin_media::backend_audio::AUDIO_BACKENDS;
use fin_media::jobs::{
    AudioCodecCaps, AudioProfile, CapBackend, CapLevel, CodecCaps, Direction, DroppedDecoder,
    EncoderCaps, ExcludedEncoder, ExclusionReason, Profile,
};
use fin_media::{AudioCodec, Chroma, Size, VideoCodec};

pub use clip::{
    CLIP_FRAMES, CLIP_RATE, CLIP_SIZE, DECODE_DEADLINE, Deadlines, MAX_SESSIONS, RETRY_BUDGET,
    RETRY_DEADLINE,
};
pub use guidance::{GAPS, Gap, GuidanceRow};

use crate::config::StreamDesc;
use crate::frame::RawFrame;
use crate::hung::EncoderSession;
use crate::registry::{EncoderBackend, ProbeResult};

/// The video rows reported: `(codec, profile, bit depth, chroma)`, the formats spec §6.2
/// names, 8-bit before 10-bit within a codec.
pub const ROWS: &[(VideoCodec, Profile, u8, Chroma)] = &[
    (VideoCodec::Av1, Profile::Main, 8, Chroma::Yuv420),
    (VideoCodec::Av1, Profile::Main, 10, Chroma::Yuv420),
    (VideoCodec::H264, Profile::High, 8, Chroma::Yuv420),
    (VideoCodec::Hevc, Profile::Main, 8, Chroma::Yuv420),
    (VideoCodec::Hevc, Profile::Main10, 10, Chroma::Yuv420),
    (VideoCodec::Vp9, Profile::Profile0, 8, Chroma::Yuv420),
    (VideoCodec::ProRes, Profile::ProRes422, 10, Chroma::Yuv422),
];

/// The audio rows reported (6C's codecs): `(codec, profile)`, AAC-LC (the codec as a whole)
/// before HE-AAC (6C Tasks 15 and 17).
pub const AUDIO_ROWS: &[(AudioCodec, Option<AudioProfile>)] = &[
    (AudioCodec::Aac, None),
    (AudioCodec::Aac, Some(AudioProfile::HeAac)),
    (AudioCodec::Opus, None),
    (AudioCodec::Mp3, None),
    (AudioCodec::Flac, None),
    (AudioCodec::Alac, None),
    (AudioCodec::Vorbis, None),
    (AudioCodec::Pcm, None),
];

/// The AV1 fixture's size (SVT-AV1 takes 64 × 64 and up).
const AV1_FIXTURE: Size = Size::new(320, 180);

/// What the probe found (the GPU and the worker's versions are the worker's to add).
#[derive(Debug, Clone)]
pub struct Report {
    pub codecs: Vec<CodecCaps>,
    pub audio: Vec<AudioCodecCaps>,
    pub encoders: Vec<EncoderCaps>,
    pub excluded: Vec<ExcludedEncoder>,
    /// The platform decoders dropped from a codec's rows (their fixture failed or timed out).
    pub dropped: Vec<DroppedDecoder>,
    /// Something was left out for a timeout (an `excluded` encoder `hung`, an intra-only clip
    /// that hung, a decoder whose fixture passed [`DECODE_DEADLINE`]), or a session count
    /// opened nothing: possibly the machine's load, so not kept for good.
    pub provisional: bool,
    /// How long the probe took.
    pub took: Duration,
}

/// This machine's backends, the set a media worker opens decoders and encoders from.
pub fn backends() -> ProbeResult {
    os::backends()
}

/// [`backends`] for the compositor's adapter: on Windows Media Foundation's backends of that
/// GPU (its hardware encoder MFT, its decoder sessions); elsewhere the same as [`backends`].
pub fn backends_on(adapter: Option<crate::config::AdapterBinding>) -> ProbeResult {
    #[cfg(windows)]
    return os::backends_on(adapter);
    #[cfg(not(windows))]
    {
        let _ = adapter;
        os::backends()
    }
}

/// The probe of this machine ([`probe`] over [`backends`]).
pub fn capabilities() -> Report {
    probe(&backends())
}

/// The probe over `backends` (tests pass fakes; the OS's queries and guidance still apply).
pub fn probe(backends: &ProbeResult) -> Report {
    probe_within(backends, Deadlines::default())
}

/// [`probe`] within `deadlines` (tests shorten them).
pub fn probe_within(backends: &ProbeResult, deadlines: Deadlines) -> Report {
    probe_with(backends, deadlines, &mut |_| {})
}

/// [`probe_within`], calling `tested` with the count so far after each backend tested (an
/// encoder's clips for a codec, a decoder's fixture): a worker's progress, so the job's stall
/// timer sees a probe still moving.
pub fn probe_with(
    backends: &ProbeResult,
    deadlines: Deadlines,
    tested: &mut dyn FnMut(u32),
) -> Report {
    let started = Instant::now();
    let budget = clip::RetryBudget::new(&deadlines);
    let mut steps = 0;
    let frames = clip::frames(CLIP_SIZE, CLIP_FRAMES);
    let mut encoders = Vec::new();
    let mut excluded = Vec::new();
    let mut fixtures: Vec<(VideoCodec, Vec<u8>)> = Vec::new();
    // An intra-only clip that hung after its clip passed (the encoder is listed, all-intra off),
    // or a session count that opened nothing.
    let mut intra_hung = false;
    for e in backends.encoders() {
        let entry = e.entry();
        for &codec in entry.encode {
            if !e.encodes(codec, None)
                || encoder_allowed(entry.class, codec, EncodePurpose::Proxy).is_err()
            {
                continue;
            }
            // Our software encoders (SVT-AV1) are listed as they are; an OS software encoder
            // (Microsoft's H.264 MFT) is tested like a hardware one: whether it works here
            // depends on the machine (an N edition has none).
            if entry.class == VendorClass::Software {
                encoders.push(software_encoder(e, codec));
                continue;
            }
            let tested_one = test_encoder(e, codec, &frames, (&deadlines, &budget));
            steps += 1;
            tested(steps);
            match tested_one {
                Ok((caps, fixture, unsure)) => {
                    intra_hung |= unsure;
                    encoders.push(caps);
                    if let Some(f) = fixture.filter(|_| !fixtures.iter().any(|(c, _)| *c == codec))
                    {
                        fixtures.push((codec, f));
                    }
                }
                Err(f) => excluded.push(ExcludedEncoder {
                    backend: entry.name.to_string(),
                    class: entry.class,
                    codec,
                    reason: f.reason,
                    code: f.code,
                }),
            }
        }
    }
    if platform_decoder(backends, VideoCodec::Av1)
        && !fixtures.iter().any(|(c, _)| *c == VideoCodec::Av1)
        && let Some(f) = av1_fixture(backends)
    {
        fixtures.push((VideoCodec::Av1, f));
    }
    let mut dropped = Dropped::default();
    let found = Found {
        backends,
        encoders: &encoders,
        excluded: &excluded,
        fixtures: &fixtures,
        deadlines,
        budget: &budget,
    };
    let codecs = (ROWS.iter())
        .map(|r| {
            let mut step = || {
                steps += 1;
                tested(steps);
            };
            row(&found, &mut dropped, *r, &mut step)
        })
        .collect();
    let hung = excluded.iter().any(|x| x.reason == ExclusionReason::Hung);
    let timed_out = (dropped.decoders.iter()).any(|d| d.reason == ExclusionReason::Hung);
    Report {
        codecs,
        audio: AUDIO_ROWS.iter().map(|(c, p)| audio_row(*c, *p)).collect(),
        encoders,
        excluded,
        provisional: hung || intra_hung || timed_out,
        dropped: dropped.decoders,
        took: started.elapsed(),
    }
}

/// A software encoder's row: listed as it is (no clip, no speed, no limit).
fn software_encoder(e: &Arc<dyn EncoderBackend>, codec: VideoCodec) -> EncoderCaps {
    EncoderCaps {
        backend: e.entry().name.to_string(),
        class: e.entry().class,
        codec,
        hw: false,
        intra_only: false,
        intra_fps: None,
        session_limit: None,
        adapter: e.adapter().map(|a| a.id),
        // Only a hardware encoder's check needs its environment (#285).
        env_id: None,
        // Filled by `finisherd` from its server data (6E Task 30), never here.
        export_quality: None,
    }
}

/// Frames per second of `frames` encoded in `took`, rounded down.
fn fps(frames: usize, took: Duration) -> u32 {
    let secs = took.as_secs_f64();
    if secs <= 0.0 {
        return u32::MAX;
    }
    (frames as f64 / secs).floor().min(u32::MAX as f64) as u32
}

/// The test clip, the intra-only clip and the session count of one hardware encoder, the
/// one-frame fixture its clip gives a decoder, and whether the report is unsure of it (the
/// intra-only clip hung, or the count opened nothing: perhaps the machine's load,
/// [`Report::provisional`]).
fn test_encoder(
    e: &Arc<dyn EncoderBackend>,
    codec: VideoCodec,
    frames: &[RawFrame],
    (d, budget): (&Deadlines, &clip::RetryBudget),
) -> Result<(EncoderCaps, Option<Vec<u8>>, bool), clip::Failure> {
    // A clip that missed its deadline is tried once more, more patiently, while the budget
    // lasts (#1018). Should the retry not open, the first one's wedged session may still hold
    // the encoder: still a hang.
    let mut wedged = Vec::new();
    let clip = match clip::encode(e, codec, frames, false, d.clip) {
        Err(f) if f.reason == ExclusionReason::Hung => {
            let retried = budget.retry(|t| clip::encode(e, codec, frames, false, Some(t)));
            match retried {
                Some(Ok(c)) => {
                    wedged.extend(f.wedged);
                    c
                }
                None => return Err(f),
                Some(Err(r)) if r.reason == ExclusionReason::OpenFailed => return Err(f),
                Some(Err(r)) => return Err(r),
            }
        }
        r => r?,
    };
    let hw = clip.session.hw();
    let fixture = clip::mux(&clip.config, CLIP_SIZE, &clip.packets[..1]);
    let mut held = vec![clip.session];
    let intra = match clip::encode(e, codec, frames, true, d.intra) {
        // A limit of one session: the clip's is closed, then intra-only opens alone.
        Err(f) if f.reason == ExclusionReason::OpenFailed => {
            held.drain(..).for_each(EncoderSession::close);
            clip::encode(e, codec, frames, true, d.intra)
        }
        r => r,
    };
    // A failed intra-only session was closed (`clip::encode`); a hung one still holds its own.
    let mut intra_hung = false;
    let (intra_only, intra_fps) = match intra {
        Ok(i) => {
            let every = i.packets.iter().all(|p| p.keyframe);
            held.push(i.session);
            (every, every.then(|| fps(frames.len(), i.took)))
        }
        Err(f) => {
            intra_hung = f.reason == ExclusionReason::Hung;
            wedged.extend(f.wedged);
            (false, None)
        }
    };
    // The clip's own session proves one, even when another process has taken every session
    // since (a busy machine: the intra-only clip and the count then open none, #1018); a count
    // that opened nothing is unmeasured, so the report is provisional and counted again.
    let counted = clip::count_sessions(e, codec, held, &wedged);
    let session_limit = counted.max(1);
    let caps = EncoderCaps {
        backend: e.entry().name.to_string(),
        class: e.entry().class,
        codec,
        hw,
        intra_only,
        intra_fps,
        session_limit: Some(session_limit),
        adapter: e.adapter().map(|a| a.id),
        // The driver build and OS build its quality check speaks for (#285): read here, on the
        // worker, and only as a digest.
        env_id: crate::quality_env(e.adapter()),
        // Filled by `finisherd` from its server data (6E Task 30), never here.
        export_quality: None,
    };
    Ok((caps, fixture, intra_hung || counted == 0))
}

/// Whether a decoder other than a software one claims 8-bit `codec`.
fn platform_decoder(backends: &ProbeResult, codec: VideoCodec) -> bool {
    let s = StreamDesc {
        codec,
        profile: None,
        bit_depth: 8,
        chroma: Chroma::Yuv420,
    };
    (backends.decoder_candidates(&s, None).iter()).any(|d| d.entry().class != VendorClass::Software)
}

/// One AV1 frame by the first software AV1 encoder (SVT-AV1), muxed.
fn av1_fixture(backends: &ProbeResult) -> Option<Vec<u8>> {
    let e = (backends.encoders().iter()).find(|e| {
        !e.hw() && e.entry().class == VendorClass::Software && e.encodes(VideoCodec::Av1, None)
    })?;
    let frames = clip::frames(AV1_FIXTURE, 1);
    let c = clip::encode(e, VideoCodec::Av1, &frames, false, None).ok()?;
    clip::mux(&c.config, AV1_FIXTURE, &c.packets)
}

/// The decoders that failed (or timed out on, [`Report::provisional`]) a codec's fixture, left
/// out of its later rows.
#[derive(Default)]
struct Dropped {
    decoders: Vec<DroppedDecoder>,
}

impl Dropped {
    /// The reason `name` was dropped from `codec`'s rows, if it was.
    fn has(&self, name: &str, codec: VideoCodec) -> Option<ExclusionReason> {
        (self.decoders.iter())
            .find(|d| d.backend == name && d.codec == codec)
            .map(|d| d.reason)
    }
}

/// What the rows are made from.
struct Found<'a> {
    backends: &'a ProbeResult,
    encoders: &'a [EncoderCaps],
    excluded: &'a [ExcludedEncoder],
    fixtures: &'a [(VideoCodec, Vec<u8>)],
    deadlines: Deadlines,
    budget: &'a clip::RetryBudget,
}

fn level(hw: Option<bool>) -> CapLevel {
    match hw {
        Some(true) => CapLevel::Hw,
        Some(false) => CapLevel::Sw,
        None => CapLevel::None,
    }
}

/// `level`, `unknown` instead of `none` when a backend of the row's direction missed its
/// deadline.
fn known(level: CapLevel, timed_out: bool) -> CapLevel {
    match level {
        CapLevel::None if timed_out => CapLevel::Unknown,
        l => l,
    }
}

/// One video row: its verified decoders, the encoders that passed (or are software), the
/// levels and the guidance. `dropped` carries the decoders that failed a fixture of a codec
/// to its later rows; `tested` is called after each fixture decoded.
fn row(
    f: &Found<'_>,
    dropped: &mut Dropped,
    (codec, profile, depth, chroma): (VideoCodec, Profile, u8, Chroma),
    tested: &mut dyn FnMut(),
) -> CodecCaps {
    let s = StreamDesc {
        codec,
        profile: Some(profile),
        bit_depth: depth,
        chroma,
    };
    let fixture = (f.fixtures.iter())
        .find(|(c, _)| *c == codec && depth == 8 && chroma == Chroma::Yuv420)
        .map(|(_, mp4)| mp4);
    let mut backends = Vec::new();
    // A decoder of this row that a timeout left out (#1018: the row is `unknown`, not `none`).
    let mut timed_out = false;
    for d in f.backends.decoder_candidates(&s, None) {
        let entry = d.entry();
        if let Some(reason) = dropped.has(entry.name, codec) {
            timed_out |= reason == ExclusionReason::Hung;
            continue;
        }
        let hw = if entry.class == VendorClass::Software {
            d.hw()
        } else if let Some(mp4) = fixture {
            // A fixture that timed out is tried once more, more patiently, while the budget
            // lasts (#1018).
            let decoded = match clip::decode(&d, mp4, f.deadlines.decode) {
                clip::Decoded::Hung => {
                    (f.budget.retry(|t| clip::decode(&d, mp4, t))).unwrap_or(clip::Decoded::Hung)
                }
                done => done,
            };
            tested();
            match decoded {
                clip::Decoded::Frame(hw) => hw,
                failed => {
                    timed_out |= matches!(failed, clip::Decoded::Hung);
                    dropped.decoders.push(DroppedDecoder {
                        backend: entry.name.to_string(),
                        class: entry.class,
                        codec,
                        reason: match failed {
                            clip::Decoded::Hung => ExclusionReason::Hung,
                            _ => ExclusionReason::Failed,
                        },
                    });
                    continue;
                }
            }
        } else {
            os::hw_decode(codec, Some(profile), depth, f.backends.adapter()).unwrap_or(d.hw())
        };
        backends.push(CapBackend {
            name: entry.name.to_string(),
            class: entry.class,
            direction: Direction::Decode,
            hw,
        });
    }
    // A row a timeout alone left without a backend is `unknown`, never `none` (#1018), and
    // only a row the timed-out backend serves.
    let decode = known(level(backends.iter().map(|b| b.hw).max()), timed_out);
    let mut enc_hw = None;
    let mut enc_timed_out = false;
    for e in f.backends.encoder_candidates(codec, Some(profile), None) {
        let entry = e.entry();
        enc_timed_out |= (f.excluded.iter()).any(|x| {
            x.backend == entry.name && x.codec == codec && x.reason == ExclusionReason::Hung
        });
        let listed = (f.encoders.iter()).find(|x| x.backend == entry.name && x.codec == codec);
        let Some(listed) = listed else { continue };
        enc_hw = enc_hw.max(Some(listed.hw));
        backends.push(CapBackend {
            name: entry.name.to_string(),
            class: entry.class,
            direction: Direction::Encode,
            hw: listed.hw,
        });
    }
    let out = |hung: bool| {
        (f.excluded.iter()).any(|x| x.codec == codec && (x.reason == ExclusionReason::Hung) == hung)
    };
    let encode = known(level(enc_hw), enc_timed_out);
    let mut gaps = Vec::new();
    if out(false) {
        gaps.push(Gap::EncoderFailedClip);
    }
    if out(true) {
        gaps.push(Gap::EncoderHungClip);
    }
    if codec == VideoCodec::ProRes && decode == CapLevel::None {
        gaps.push(Gap::ProResPlugin);
    }
    if codec == VideoCodec::Hevc && encode == CapLevel::None {
        gaps.push(Gap::HevcExportPlugin);
    }
    gaps.extend(os::gaps(codec, decode, encode, f.backends.adapter()));
    CodecCaps {
        codec,
        profile: Some(profile),
        bit_depth: Some(depth),
        decode,
        encode,
        backends,
        guidance: guidance::lines(&gaps),
    }
}

/// One audio row: the build's audio backends for `codec` (and `profile`: those that decode it;
/// none encodes a profile beyond the base one), with the OS's gaps.
fn audio_row(codec: AudioCodec, profile: Option<AudioProfile>) -> AudioCodecCaps {
    let mut backends = Vec::new();
    let of = |direction: Direction| {
        AUDIO_BACKENDS
            .iter()
            .filter(move |b| match (direction, profile) {
                (Direction::Decode, None) => b.decode.contains(&codec),
                (Direction::Decode, Some(p)) => {
                    b.decode.contains(&codec) && b.decode_profiles.contains(&p)
                }
                (Direction::Encode, None) => b.encode.contains(&codec),
                (Direction::Encode, Some(_)) => false,
            })
            // An OS backend this machine lacks (Media Foundation on an N edition) is not listed.
            .filter(|b| os::audio_backend_here(b.name))
            .map(move |b| CapBackend {
                name: b.name.to_string(),
                class: b.class,
                direction,
                hw: false,
            })
    };
    backends.extend(of(Direction::Decode));
    let decode = level(backends.iter().map(|b| b.hw).max());
    let first_encoder = backends.len();
    backends.extend(of(Direction::Encode));
    let encode = level(backends[first_encoder..].iter().map(|b| b.hw).max());
    AudioCodecCaps {
        codec,
        profile,
        decode,
        encode,
        backends,
        guidance: guidance::lines(&os::audio_gaps(codec, profile, decode, encode)),
    }
}
