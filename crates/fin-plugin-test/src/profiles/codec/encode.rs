//! The `codec` profile for encoders (media §13.5, pl §10.1; plan 8H Task 30). An encoder
//! passes when, asked for the generated pictures ([`fixtures::raw_frames`], no key frame
//! forced) with a key frame every [`GOP`] frames (`config.gop`):
//! - **count**: it gives exactly one packet per frame, each pts once, the last ones only after
//!   the flush and the end only then (a dropped, repeated or lost-in-flush frame fails);
//! - **gop**: its key frames are the requested ones, every [`GOP`]th frame and no other: by the
//!   packets' flags, by the bitstream's own headers where the subject reads them
//!   ([`Encoder::bitstream_keys`], [`super::bitstream`]), and by a fresh decoder starting at
//!   each requested key frame and showing it;
//! - **roundTrip**: decoded by the reference decoder ([`Encoder::decode`]: a built-in's
//!   `fin-codecs` decoder, a plugin's own decoder of the codec), every frame comes back once,
//!   in order, carrying its frame id, within T5 of the picture sent (PSNR ≥ [`T5_PSNR`] dB over
//!   every sample, SSIM ≥ [`T5_SSIM`] over the luma: `fin_media::quality`, spec §13.2);
//! - **caps**: it opens for every 8-bit 4:2:0 `encode` entry it declares and never holds more
//!   frames than the `delay` its session reports; and keeps the ring rules (`ring`, a helper).
//!
//! An encoder with no reference decoder for its codec has its round trip and its key frames'
//! decode skipped, and named.

use fin_jobs::JobError;
use fin_jobs::worker::CancelToken;
use fin_media::Size;
use fin_media::quality::{psnr_nv12, ssim_luma};
use fin_plugin_api::manifest::{CodecBackendCaps, CodecBackendContribution, CodecChroma};
use serde_json::{Value, json};

use super::checks::{
    DRAIN_READS, broken, decode, error_details, first, guarded, ring_breach, root_code,
};
use super::fixtures::{FRAMES, GOP, picture, raw_frames, stream};
use super::{CodecCaps, CodecStream, Fixture, Frame, Ids, Outcome, Packet, Subject, finding};
use crate::Finding;

/// T5's floors (media §13.2).
pub const T5_PSNR: f64 = 38.0;
pub const T5_SSIM: f64 = 0.97;

/// What the encoder says it does: a plugin's manifest entry, or a built-in's registry facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodeDeclared {
    pub id: String,
    pub encode: Vec<CodecBackendCaps>,
}

impl EncodeDeclared {
    pub fn of(c: &CodecBackendContribution) -> EncodeDeclared {
        EncodeDeclared {
            id: c.id.clone(),
            encode: c.encode.clone(),
        }
    }
}

/// An encoder under test.
pub trait Encoder {
    /// Opens an encode session of `stream` asked for a key frame every `gop` frames.
    fn open_session(
        &mut self,
        stream: &CodecStream,
        gop: u32,
        cancel: &CancelToken,
    ) -> Result<Box<dyn EncodeSession + '_>, JobError>;

    /// `fixture` (packets of this encoder's, in its output order; a slice of them from a key
    /// frame) through the reference decoder: the frames in output order. `CODEC_UNAVAILABLE`
    /// when there is none for the codec.
    fn decode(&mut self, fixture: &Fixture) -> Result<Vec<Frame>, JobError>;

    /// Which packets the bitstream itself marks as key frames, where the subject reads its
    /// headers; `None` leaves the check to the flags and the decoder.
    fn bitstream_keys(&self, fixture: &Fixture) -> Option<Vec<bool>> {
        let _ = fixture;
        None
    }

    /// Process-level findings since the last audit (a helper's ring rules).
    fn audit(&mut self) -> Vec<Finding> {
        Vec::new()
    }
}

/// An open encode session.
pub trait EncodeSession {
    /// The capabilities the session reported when it opened (`delay`: frames it may hold).
    fn caps(&self) -> CodecCaps;
    fn send(&mut self, frames: &[Frame]) -> Result<(), JobError>;
    /// The packets ready now, and whether the stream ended (only after [`Self::flush`]).
    fn receive(&mut self) -> Result<(Vec<Packet>, bool), JobError>;
    /// The end of the input: what the session holds comes out, then the end.
    fn flush(&mut self) -> Result<(), JobError>;
    /// The stream's extradata (an `avcC`), read once it ended.
    fn extradata(&mut self) -> Vec<u8> {
        Vec::new()
    }
}

/// `subject` through the reference decoder `decoder` from a fresh session: the frames in
/// output order (the decode `check` runs, without its packet accounting).
pub fn decode_all(decoder: &mut dyn Subject, fixture: &Fixture) -> Result<Vec<Frame>, JobError> {
    let mut s = decoder.open(fixture, &CancelToken::new())?;
    decode(s.as_mut(), &fixture.packets).map(|d| d.frames)
}

/// The streams the profile encodes for `declared`: one per 8-bit 4:2:0 `encode` entry at the
/// generated size; the others named as skipped.
pub fn encode_streams(declared: &EncodeDeclared) -> (Vec<CodecStream>, Vec<String>) {
    let (mut set, mut skipped) = (Vec::new(), Vec::new());
    for c in &declared.encode {
        if !c.bit_depths.contains(&8) || !c.chroma.contains(&CodecChroma::Yuv420) {
            skipped.push(format!(
                "{} {:?}-bit {:?}: no 8-bit 4:2:0 fixture (encode)",
                c.codec, c.bit_depths, c.chroma
            ));
            continue;
        }
        let s = stream(&c.codec, c.profiles.first().cloned());
        if !set.contains(&s) {
            set.push(s);
        }
    }
    (set, skipped)
}

/// Runs every encoder check on `subject` for each stream of [`encode_streams`].
pub fn check_encoder(subject: &mut dyn Encoder, declared: &EncodeDeclared) -> Outcome {
    let (streams, skipped) = encode_streams(declared);
    let mut run = Run {
        subject,
        out: Outcome {
            skipped,
            ..Outcome::default()
        },
    };
    for s in &streams {
        run.stream(s);
    }
    let mut seen = Vec::new();
    run.out.findings.retain(|f| {
        let key = (
            f.check,
            f.code.clone(),
            f.command.clone(),
            f.message.clone(),
        );
        let new = !seen.contains(&key);
        seen.push(key);
        new
    });
    run.out
}

/// One encode: the packets in output order, the most frames held, an end before the flush.
struct Encoded {
    packets: Vec<Packet>,
    extradata: Vec<u8>,
    held: u64,
    delay: u32,
    early_end: bool,
}

/// Feeds the pictures one at a time (reading after each), flushes, reads to the end.
fn encode(s: &mut dyn EncodeSession, frames: &[Frame]) -> Result<Encoded, JobError> {
    let delay = s.caps().delay;
    let (mut packets, mut held, mut early_end) = (Vec::new(), 0u64, false);
    for (i, f) in frames.iter().enumerate() {
        guarded(|| s.send(std::slice::from_ref(f)))?;
        let (got, eos) = guarded(|| s.receive())?;
        packets.extend(got);
        early_end |= eos;
        held = held.max((i as u64 + 1).saturating_sub(packets.len() as u64));
    }
    guarded(|| s.flush())?;
    let mut idle = 0;
    loop {
        let (got, eos) = guarded(|| s.receive())?;
        idle = if got.is_empty() { idle + 1 } else { 0 };
        packets.extend(got);
        if eos {
            let extradata = s.extradata();
            return Ok(Encoded {
                packets,
                extradata,
                held,
                delay,
                early_end,
            });
        }
        if idle > DRAIN_READS {
            return Err(JobError::new(
                "PLUGIN_PROTOCOL",
                format!("no end of stream after a flush and {DRAIN_READS} empty reads"),
            ));
        }
    }
}

struct Run<'a> {
    subject: &'a mut dyn Encoder,
    out: Outcome,
}

impl Run<'_> {
    fn push(&mut self, f: Finding) {
        self.out.findings.push(f);
    }

    fn audit(&mut self) {
        let found = self.subject.audit();
        self.out.findings.extend(found);
    }

    /// A failure as the check it broke: a ring breach is `ring`, a broken backend `robust`.
    fn failed(&mut self, check: &'static str, code: &str, name: &str, what: &str, e: &JobError) {
        let (check, code) = if ring_breach(e) {
            ("ring", "SHM_REFUSED")
        } else if broken(e) {
            ("robust", root_code(e))
        } else {
            (check, code)
        };
        let message = format!("{what}: {}: {}", e.code, e.message);
        self.push(finding(check, code, Some(name), message, error_details(e)));
    }

    fn stream(&mut self, s: &CodecStream) {
        let name = format!("{}-{}x{}", s.codec, s.width, s.height);
        let mut frames = raw_frames(s);
        for f in &mut frames {
            f.info.keyframe = false;
        }
        let encoded = self
            .subject
            .open_session(s, GOP, &CancelToken::new())
            .and_then(|mut session| encode(session.as_mut(), &frames));
        self.audit();
        let e = match encoded {
            Ok(e) => e,
            Err(e) => {
                let what = format!("the declared {} encoder did not encode", s.codec);
                self.failed("caps", "CODEC_CAPS_UNTRUTHFUL", &name, &what, &e);
                return;
            }
        };
        self.out.encoded.push(name.clone());
        self.caps(&name, &e);
        self.count(&name, &e);
        let fixture = Fixture {
            name: name.clone(),
            stream: s.clone(),
            extradata: e.extradata,
            packets: e.packets,
            ids: Ids::Pattern,
            reference: None,
        };
        self.gop(&fixture);
        self.round_trip(&fixture);
        self.audit();
    }

    fn caps(&mut self, name: &str, e: &Encoded) {
        if e.held > u64::from(e.delay) {
            self.push(finding(
                "caps",
                "CODEC_CAPS_UNTRUTHFUL",
                Some(name),
                format!(
                    "the session held {} frames without a packet; it reports a delay of {}",
                    e.held, e.delay
                ),
                json!({ "held": e.held, "delay": e.delay }),
            ));
        }
    }

    /// One packet per frame, each pts once; the end only after the flush.
    fn count(&mut self, name: &str, e: &Encoded) {
        let n = i64::from(FRAMES);
        let times = |pts: i64| e.packets.iter().filter(|p| p.info.pts == pts).count();
        let missing: Vec<i64> = (0..n).filter(|&t| times(t) == 0).collect();
        let repeated: Vec<i64> = (0..n).filter(|&t| times(t) > 1).collect();
        let stray: Vec<i64> = (e.packets.iter().map(|p| p.info.pts))
            .filter(|t| !(0..n).contains(t))
            .collect();
        if e.packets.len() as i64 != n || !missing.is_empty() || !repeated.is_empty() {
            self.push(finding(
                "count",
                "CODEC_FRAME_COUNT",
                Some(name),
                format!(
                    "{} packets for {n} frames: {} missing, {} repeated, {} not sent",
                    e.packets.len(),
                    missing.len(),
                    repeated.len(),
                    stray.len()
                ),
                json!({
                    "frames": n,
                    "packets": e.packets.len(),
                    "missing": missing,
                    "repeated": repeated,
                    "stray": first(stray.into_iter().map(Value::from).collect()),
                }),
            ));
        }
        if e.early_end {
            self.push(finding(
                "count",
                "CODEC_FRAME_COUNT",
                Some(name),
                "the session ended its stream before the flush",
                Value::Null,
            ));
        }
    }

    /// The key frames are every [`GOP`]th frame's, by flag and by the bitstream; and a fresh
    /// decoder shows each requested one from its packet on.
    fn gop(&mut self, f: &Fixture) {
        let n = i64::from(FRAMES);
        let expected: Vec<i64> = (0..n).step_by(GOP as usize).collect();
        let keys_of = |is_key: &dyn Fn(usize, &Packet) -> bool| -> Vec<i64> {
            let mut k: Vec<i64> = (f.packets.iter().enumerate())
                .filter(|(i, p)| is_key(*i, p))
                .map(|(_, p)| p.info.pts)
                .collect();
            k.sort_unstable();
            k
        };
        let flagged = keys_of(&|_, p| p.info.keyframe);
        let bitstream = self.subject.bitstream_keys(f).map(|b| {
            let b = &b;
            keys_of(&|i, _| b.get(i).copied().unwrap_or(false))
        });
        if flagged != expected || bitstream.as_ref().is_some_and(|b| *b != expected) {
            self.push(finding(
                "gop",
                "CODEC_GOP_NOT_KEPT",
                Some(&f.name),
                format!(
                    "a key frame every {GOP} frames was asked for: key frames {expected:?}; \
                     flagged {flagged:?}, in the bitstream {bitstream:?}"
                ),
                json!({ "gop": GOP, "expected": expected, "flagged": flagged, "bitstream": bitstream }),
            ));
        }
        self.keys_decode(f, &expected);
    }

    /// Each requested key frame after the first, decoded from its packet on by a fresh session.
    fn keys_decode(&mut self, f: &Fixture, expected: &[i64]) {
        let mut not = Vec::new();
        for &k in expected.iter().skip(1) {
            let Some(at) = f.packets.iter().position(|p| p.info.pts == k) else {
                // A missing packet is `count`'s.
                continue;
            };
            let end = (at + GOP as usize).min(f.packets.len());
            let slice = Fixture {
                name: format!("{}/from-{k}", f.name),
                packets: f.packets[at..end].to_vec(),
                reference: None,
                ..f.clone()
            };
            match self.subject.decode(&slice) {
                Err(e) if e.code == "CODEC_UNAVAILABLE" => return,
                Err(e) => not.push(json!({ "frame": k, "error": e.code })),
                Ok(frames) => {
                    let shown = frames.iter().find(|fr| fr.info.pts == k);
                    let id = shown.and_then(|fr| f.id_of(fr));
                    if id != Some(k as u32) {
                        not.push(json!({ "frame": k, "id": id }));
                    }
                }
            }
        }
        if !not.is_empty() {
            self.push(finding(
                "gop",
                "CODEC_GOP_NOT_KEPT",
                Some(&f.name),
                format!(
                    "{} requested key frame(s) do not decode from their own packet on",
                    not.len()
                ),
                json!({ "gop": GOP, "frames": first(not) }),
            ));
        }
    }

    /// Decoded, every frame comes back once, in order, with its id, within T5.
    fn round_trip(&mut self, f: &Fixture) {
        let frames = match self.subject.decode(f) {
            Ok(v) => v,
            Err(e) if e.code == "CODEC_UNAVAILABLE" => {
                self.out.skipped.push(format!(
                    "{}: round trip and key frame decode (no reference decoder: {})",
                    f.name, e.message
                ));
                return;
            }
            Err(e) => {
                let what = "the encoded stream did not decode";
                self.failed("roundTrip", "CODEC_ROUND_TRIP", &f.name, what, &e);
                return;
            }
        };
        let n = FRAMES as usize;
        if frames.len() != n {
            self.push(finding(
                "count",
                "CODEC_FRAME_COUNT",
                Some(&f.name),
                format!("{} frames decoded for {n} sent", frames.len()),
                json!({ "frames": n, "decoded": frames.len() }),
            ));
        }
        let wrong: Vec<Value> = (frames.iter().enumerate())
            .filter_map(|(i, fr)| {
                let id = f.id_of(fr);
                (fr.info.pts != i as i64 || id != Some(i as u32))
                    .then(|| json!({ "index": i, "pts": fr.info.pts, "id": id }))
            })
            .collect();
        if !wrong.is_empty() {
            self.push(finding(
                "roundTrip",
                "CODEC_FRAME_ID",
                Some(&f.name),
                format!("{} decoded frame(s) not at their frame id", wrong.len()),
                json!({ "wrong": first(wrong) }),
            ));
        }
        self.t5(f, &frames);
    }

    fn t5(&mut self, f: &Fixture, frames: &[Frame]) {
        let size = Size::new(f.stream.width, f.stream.height);
        let mut below: Vec<(f64, Value)> = Vec::new();
        for fr in frames {
            let Some(pts) = u32::try_from(fr.info.pts).ok().filter(|p| *p < FRAMES) else {
                continue;
            };
            let sent = picture(pts, size.width, size.height);
            let Some((psnr, ssim)) = t5_of(size, &sent, &fr.data) else {
                let bytes = fr.data.len();
                below.push((
                    0.0,
                    json!({ "pts": pts, "bytes": bytes, "want": sent.len() }),
                ));
                continue;
            };
            if psnr < T5_PSNR || ssim < T5_SSIM {
                let p = (psnr.is_finite()).then_some(psnr);
                below.push((psnr, json!({ "pts": pts, "psnr": p, "ssim": ssim })));
            }
        }
        if below.is_empty() {
            return;
        }
        below.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.push(finding(
            "roundTrip",
            "CODEC_ROUND_TRIP_T5",
            Some(&f.name),
            format!(
                "{} decoded frame(s) are not within T5 of the pictures sent (PSNR ≥ {T5_PSNR} dB, \
                 SSIM ≥ {T5_SSIM})",
                below.len()
            ),
            json!({ "worst": first(below.into_iter().map(|(_, v)| v).collect()) }),
        ));
    }
}

/// PSNR over every sample and luma SSIM of two tight 8-bit 4:2:0 frames of `size`; `None`
/// when `got` is not one.
pub fn t5_of(size: Size, sent: &[u8], got: &[u8]) -> Option<(f64, f64)> {
    if got.len() != sent.len() {
        return None;
    }
    let luma = size.width as usize * size.height as usize;
    let (ay, auv) = sent.split_at(luma);
    let (by, buv) = got.split_at(luma);
    let psnr = psnr_nv12(size, ay, auv, by, buv);
    // Grey RGBA of the luma: `ssim_luma`'s BT.709 weights sum to one, so it measures Y itself.
    let grey = |y: &[u8]| -> Vec<u8> { y.iter().flat_map(|v| [*v, *v, *v, 255]).collect() };
    let ssim = ssim_luma(&grey(ay), &grey(by), size.width);
    Some((psnr, ssim))
}
