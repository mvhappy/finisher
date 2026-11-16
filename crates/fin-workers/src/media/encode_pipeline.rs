//! Proxy frames to a CFR MP4 through one encoder session (plan 6B-1 Task 14; Decisions 5, 7, 8,
//! 20): the session comes from `fin_codecs::open_encoder` (the one place an encoder is opened,
//! under `encoder_allowed`) for `EncodePurpose::Proxy`, or `EncodePurpose::Matte` (6D Task 17:
//! a matte at its source's sample table, [`Track::table`]; the policy refuses it a `gpu`
//! encoder); exports are 6E's, with their own pipeline. Frame `i` is sent with pts `i` and a forced
//! keyframe every `gop` frames, and each packet is muxed as it comes out at `i × tick` in a track
//! of `timescale` (fast start: the `moov` goes in the reserve after `ftyp`). Packets must come
//! out one per frame in order (no B-frames, no reordering): anything else is `ENCODE_FAILED`.
//!
//! When the session moves to another encoder (`ENCODER_HUNG`'s fallback, Decision 20), the
//! output is made again from frame 0 with the new encoder's configuration record.
//!
//! An audio track (proxy recipe v2, 6C plan Task 20: [`encode_with_audio`]) is added after the
//! video one, its packets already encoded (`proxy_audio`); each is muxed once the video has
//! reached its start time, so the file interleaves the two by time, and the rest after the
//! last frame.

use std::fs::File;
use std::time::Instant;

use fin_codecs::{EncoderConfig, EncoderSession, Fed, Output, ProbeResult, RawFrame, open_encoder};
use fin_container::{Mp4Options, Mp4Writer, TrackRef, VideoTrackConfig};
use fin_core::{CoreError, Rational};
use fin_media::backend::{BackendEntry, EncodePurpose};
use fin_media::jobs::ProxyFallback;
use fin_media::{ColourTags, Rotation, SampleTable};
use serde_json::json;

use super::proxy_audio::{AudioPackets, PacketReader};

/// Where and how the frames are muxed.
pub struct Track<'a> {
    pub timescale: u32,
    /// Ticks per frame (CFR; unused with `table`).
    pub tick: u32,
    /// The encoded stream's colour tags (the `colr` box).
    pub colour: ColourTags,
    /// Frame `i` at the table's frame `i` (a matte, 6D Decision 22): its time and the gap to the
    /// next frame (the last frame's own duration), in the table's timescale (`timescale` must be
    /// it), the first frame's time as an empty edit. No audio beside it. `None`: CFR, `i × tick`.
    pub table: Option<&'a SampleTable>,
}

impl Track<'_> {
    /// Frame `i`'s decode time (its presentation time) and duration in the track.
    fn slot(&self, i: u64, entry: &BackendEntry) -> Result<(i64, u32), CoreError> {
        let Some(table) = self.table else {
            let at = (i as i64)
                .checked_mul(self.tick as i64)
                .ok_or_else(|| encode_failed("the track's time overflows", entry))?;
            return Ok((at, self.tick));
        };
        let frames = table.frames();
        let f = frames
            .get(i as usize)
            .ok_or_else(|| encode_failed(format!("frame {i} is past the source's table"), entry))?;
        let duration = match frames.get(i as usize + 1) {
            Some(next) => u32::try_from(next.pts - f.pts)
                .map_err(|_| encode_failed("a source frame lasts too long", entry))?,
            None => f.duration,
        };
        Ok((f.pts - frames[0].pts, duration))
    }
}

/// `(timescale, ticks per frame)` for a CFR track at `rate`: `rate.num × 1000` ticks a second
/// and `rate.den × 1000` a frame when they fit, else the rate's own terms.
pub fn timing(rate: Rational) -> Result<(u32, u32), CoreError> {
    let (num, den) = (rate.num(), rate.den());
    if num <= 0 || den <= 0 {
        return Err(
            CoreError::new("MEDIA_CORRUPT", "the source has no frame rate")
                .with_details(json!({ "at": "nominalRate" })),
        );
    }
    let fit = |v: i64| u32::try_from(v).ok().filter(|v| *v > 0);
    match (fit(num * 1000), fit(den * 1000)) {
        (Some(t), Some(d)) => Ok((t, d)),
        _ => match (fit(num), fit(den)) {
            (Some(t), Some(d)) => Ok((t, d)),
            _ => Err(CoreError::new(
                "MEDIA_LIMIT",
                "the source's frame rate does not fit a track",
            )
            .with_details(json!({ "limit": "rate" }))),
        },
    }
}

/// What an encode produced.
#[derive(Debug)]
pub struct Encoded {
    /// The encoder that made the output.
    pub entry: &'static BackendEntry,
    /// It encoded on hardware (the session's own answer, as `media.capabilities` reports it).
    pub hw: bool,
    pub fell_back: Vec<ProxyFallback>,
    pub frames: u64,
}

/// The caller's side of an encode: the pictures, a check between frames (progress, cancel) and
/// the output file (made new for every start, so a restart truncates).
pub trait Frames {
    fn frame(&mut self, i: u64) -> Result<RawFrame, CoreError>;
    fn between(&mut self, done: u64) -> Result<(), CoreError>;
    fn output(&mut self) -> Result<File, CoreError>;
    /// The time `backend` took to take one frame and give what it had (its send and receive
    /// calls; the end of the stream counts as one more), for `render.stats`' `encode` rows.
    fn encoded(&mut self, _backend: &'static str, _micros: u64) {}
}

fn encode_failed(message: impl Into<String>, entry: &BackendEntry) -> CoreError {
    CoreError::new("ENCODE_FAILED", message).with_details(json!({ "backend": entry.name }))
}

fn micros(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX)
}

/// The bytes the `moov` of `frames` samples may need, reserved after `ftyp`.
fn moov_reserve(frames: u64) -> u64 {
    (64 << 10) + frames.saturating_mul(24)
}

/// The audio track being muxed beside the video: its packets and the next one due.
struct AudioMux<'a> {
    a: &'a AudioPackets,
    r: PacketReader<'a>,
    track: TrackRef,
    next: usize,
}

impl AudioMux<'_> {
    /// Writes the packets that start before video frame `frames` (`frames × tick` in the video
    /// timescale), or all of them (`None`).
    fn up_to(
        &mut self,
        w: &mut Mp4Writer<File>,
        t: &Track,
        frames: Option<u64>,
    ) -> Result<(), CoreError> {
        let rate = self.a.track.sample_rate as u128;
        while self.next < self.a.len() {
            let start = self.next as u64 * self.a.frame as u64;
            // start / rate < frames × tick / timescale, exactly.
            if let Some(f) = frames
                && start as u128 * t.timescale as u128 >= f as u128 * t.tick as u128 * rate
            {
                break;
            }
            let at = i64::try_from(start).map_err(|_| {
                CoreError::new("ENCODE_FAILED", "the audio track's time overflows")
                    .with_details(json!({ "backend": "libopus" }))
            })?;
            let packet = self.r.next(self.next)?;
            w.write(self.track, packet, at, at, self.a.frame, true)?;
            self.next += 1;
        }
        Ok(())
    }
}

/// Writes one packet; `next` is the frame index the packet must carry.
fn write(
    w: &mut Mp4Writer<File>,
    track: TrackRef,
    t: &Track,
    p: &fin_codecs::EncodedPacket,
    next: &mut u64,
    entry: &BackendEntry,
) -> Result<(), CoreError> {
    if p.pts < 0 || p.pts as u64 != *next {
        return Err(encode_failed(
            format!(
                "the encoder gave frame {} where frame {next} was due (reordered or dropped)",
                p.pts
            ),
            entry,
        ));
    }
    let (at, duration) = t.slot(*next, entry)?;
    w.write(track, &p.data, at, at, duration, p.keyframe)?;
    *next += 1;
    Ok(())
}

fn start<'a>(
    session: &mut EncoderSession,
    t: &Track,
    cfg: &EncoderConfig,
    frames: u64,
    src: &mut dyn Frames,
    audio: Option<&'a AudioPackets>,
) -> Result<(Mp4Writer<File>, TrackRef, Option<AudioMux<'a>>), CoreError> {
    let config = session.config()?;
    let audio_samples = audio.map_or(0, |a| a.len() as u64);
    let opts = Mp4Options {
        moov_reserve: moov_reserve(frames.saturating_add(audio_samples)),
        ..Mp4Options::default()
    };
    let mut w = Mp4Writer::new(src.output()?, opts)?;
    let track = w.add_video(VideoTrackConfig {
        config,
        coded: cfg.size,
        timescale: t.timescale,
        rotation: Rotation::R0,
        pixel_aspect: Rational::from_int(1),
        colour: t.colour,
        hdr: None,
    })?;
    if let Some(first) = t.table.and_then(|table| table.frames().first())
        && first.pts > 0
    {
        w.delay_start(track, first.pts as u64)?;
    }
    let audio = match audio {
        Some(a) => Some(AudioMux {
            a,
            r: a.reader()?,
            track: w.add_audio(a.track.clone())?,
            next: 0,
        }),
        None => None,
    };
    Ok((w, track, audio))
}

/// Encodes `frames` frames from `src` with `cfg` (keyframes forced every `cfg.gop.interval()`)
/// into `src.output()`. `cfg.purpose` must be `Proxy` or `Matte` (`INTERNAL` otherwise). Video
/// only: the form the matte and the unit tests use; the proxy calls [`encode_with_audio`].
pub fn encode(
    caps: &ProbeResult,
    cfg: &EncoderConfig,
    t: &Track,
    frames: u64,
    src: &mut dyn Frames,
) -> Result<Encoded, CoreError> {
    encode_with_audio(caps, cfg, t, frames, src, None)
}

/// Encodes `frames` frames from `src` with `cfg` (keyframes forced every `cfg.gop.interval()`)
/// into `src.output()`, with `audio`'s packets muxed beside them (module docs). `cfg.purpose`
/// must be `Proxy` or `Matte` (`INTERNAL` otherwise).
pub fn encode_with_audio(
    caps: &ProbeResult,
    cfg: &EncoderConfig,
    t: &Track,
    frames: u64,
    src: &mut dyn Frames,
    audio: Option<&AudioPackets>,
) -> Result<Encoded, CoreError> {
    if !matches!(cfg.purpose, EncodePurpose::Proxy | EncodePurpose::Matte)
        || (audio.is_some() && t.table.is_some())
    {
        return Err(CoreError::new(
            "INTERNAL",
            "the pipeline encodes proxies (with their audio) and mattes (at a table) only",
        ));
    }
    let mut session = open_encoder(cfg, caps)?;
    let every = u64::from(cfg.gop.interval());
    'again: loop {
        let (mut w, track, mut audio) = start(&mut session, t, cfg, frames, src, audio)?;
        let entry = session.entry();
        let mut next = 0u64;
        for i in 0..frames {
            src.between(i)?;
            let frame = src.frame(i)?;
            let started = Instant::now();
            if session.send(frame, i as i64, i % every == 0)? == Fed::Restart {
                continue 'again;
            }
            loop {
                match session.receive()? {
                    Output::Packet(p) => {
                        write(&mut w, track, t, &p, &mut next, entry)?;
                        if let Some(a) = audio.as_mut() {
                            a.up_to(&mut w, t, Some(next))?;
                        }
                    }
                    Output::Pending | Output::End => break,
                    Output::Restart => continue 'again,
                }
            }
            src.encoded(entry.name, micros(started));
        }
        src.between(frames)?;
        let started = Instant::now();
        if session.finish()? == Fed::Restart {
            continue 'again;
        }
        loop {
            match session.receive()? {
                Output::Packet(p) => {
                    write(&mut w, track, t, &p, &mut next, entry)?;
                    if let Some(a) = audio.as_mut() {
                        a.up_to(&mut w, t, Some(next))?;
                    }
                }
                Output::End => break,
                Output::Pending => {}
                Output::Restart => continue 'again,
            }
        }
        src.encoded(entry.name, micros(started));
        if next != frames {
            return Err(encode_failed(
                format!("{next} packets for {frames} frames"),
                entry,
            ));
        }
        if let Some(a) = audio.as_mut() {
            a.up_to(&mut w, t, None)?;
        }
        drop(w.finish()?);
        let fell_back = session
            .fell_back()
            .iter()
            .map(|n| ProxyFallback {
                from: n.from.to_string(),
                to: n.to.to_string(),
                reason: match n.reason {
                    fin_codecs::FallbackReason::OpenFailed => "openFailed",
                    fin_codecs::FallbackReason::Hung => "hung",
                }
                .to_string(),
            })
            .collect();
        return Ok(Encoded {
            entry,
            hw: session.hw(),
            fell_back,
            frames,
        });
    }
}

#[cfg(test)]
#[path = "encode_pipeline_tests.rs"]
mod tests;
