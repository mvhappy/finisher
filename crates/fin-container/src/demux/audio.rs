//! The first audio track of an MP4/MOV file: its rate and channels, and what it presents (spec
//! §10.2, 6C plan Decision 22): an edit list's runs; else, for AAC, the `iTunSMPB` trim when it
//! adds up to the track ([`itunes`]); else everything after the codec's own delay.
//!
//! An AAC track's channels are its AudioSpecificConfig's ([`aac::AacOutput`]), the sample
//! entry's only when the config states none: Apple's tools write `channelcount = 2` for 5.1.
//! Its rate is the one the decoder outputs: for SBR the config signals (HE-AAC), twice the core
//! rate Apple's entries state, the `iTunSMPB` (in core samples) scaled to it.

use std::io::{Read, Seek};

use fin_core::{CoreError, Rational};
use fin_media::{AudioCodec, AudioTrackInfo};

use super::edit_list::{self, AudioRun};
use super::itunes::{self, Smpb};
use super::reader::{BoxHeader, Reader, be_u32};
use super::table::{Boxes, Sample};
use super::{AudioTrack, Trak, aac, codec_config};
use crate::{CodecConfig, TrackRef};

/// `sgpd` `roll` distance (in samples of one AAC frame), if any.
fn roll(rd: &mut Reader<impl Read + Seek>, b: &Boxes) -> Result<Option<i16>, CoreError> {
    let Some(h) = &b.sgpd else { return Ok(None) };
    let body = rd.body(h)?;
    if body.get(4..8) != Some(b"roll") || body.first() != Some(&1) {
        return Ok(None);
    }
    // Version 1: default_length, entry_count, then (description_length if 0) roll_distance.
    let len = be_u32(&body, 8).unwrap_or(0);
    let at = if len == 0 { 20 } else { 16 };
    Ok(body
        .get(at..at + 2)
        .map(|b| i16::from_be_bytes([b[0], b[1]])))
}

/// The `iTunSMPB` trim of a track of `total` samples, its counts (at the sample entry's rate)
/// times `k` (the SBR factor): `(runs, priming, padding, presented)` when its priming, length
/// and padding are exactly the track's samples and it presents some. Anything else (a stale
/// item after an edit, a length past the track, another rate's numbers) is not trusted: the
/// item is ignored whole and the track reads as without it.
fn trim(s: Smpb, k: u64, total: u64) -> Option<(Vec<AudioRun>, u64, u64, u64)> {
    let (priming, padding, length) = (
        s.priming.checked_mul(k)?,
        s.padding.checked_mul(k)?,
        s.length.checked_mul(k)?,
    );
    let s = Smpb {
        priming,
        padding,
        length,
    };
    let end = s.priming.checked_add(s.length)?;
    (s.length > 0 && end.checked_add(s.padding)? == total).then(|| {
        let run = AudioRun {
            at: 0,
            from: s.priming,
            to: end,
        };
        (vec![run], s.priming, s.padding, s.length)
    })
}

/// The audio track `t` of `samples` (in a movie of `movie_ts` whose children are
/// `moov_parts`): its info, the track, and the movie duration it presents. `None` without a
/// sample description.
pub(super) fn track<R: Read + Seek>(
    rd: &mut Reader<R>,
    t: &Trak,
    samples: Vec<Sample>,
    movie_ts: u32,
    moov_parts: &[BoxHeader],
) -> Result<Option<(AudioTrackInfo, AudioTrack, Rational)>, CoreError> {
    let Some(stsd) = t.boxes.stsd else {
        return Ok(None);
    };
    let e = codec_config::entry(rd, &stsd, false, 6)?;
    let (entry_channels, entry_rate) = e.audio.unwrap_or((0, 0));
    let out = match &e.config {
        CodecConfig::Aac { esds } => aac::from_esds(esds),
        _ => None,
    };
    let channels = out.and_then(|o| o.channels).unwrap_or(entry_channels);
    // The sample entry's rate, else the AAC config's core; the media timescale only as a last
    // resort (a time unit, which a file may set to anything). Signalled SBR decodes at twice
    // the core Apple's entries state: the rate is the decoder's, and the samples the entry's
    // rate counts (`iTunSMPB`, an `sgpd` roll) are scaled by `k`. Implicit SBR is not
    // signalled: the stated rate stands, as AudioToolbox then outputs the core (Media
    // Foundation outputs the SBR rate: refused `DECODE_FAILED` on Windows, a known limit).
    let stated = Some(entry_rate)
        .filter(|r| *r > 0)
        .or(out.map(|o| o.core_rate))
        .unwrap_or(t.timescale);
    let k = out.map_or(1, |o| o.sbr_factor(stated));
    let rate = stated.saturating_mul(k);
    let to_samples =
        |ticks: u64| (ticks as u128 * rate as u128 / t.timescale.max(1) as u128) as u64;
    let ticks: u64 = samples.iter().map(|s| s.duration as u64).sum();
    let total = to_samples(ticks);
    let aac = matches!(e.config, CodecConfig::Aac { .. });
    let smpb = match t.edits.is_empty() && aac {
        true => itunes::smpb(rd, moov_parts).and_then(|s| trim(s, k.into(), total)),
        false => None,
    };
    let trimmed = smpb.is_some();
    // Without an edit list or `iTunSMPB`, everything after the codec's own delay is presented.
    let (runs, priming, padding, presented) = if let Some(s) = smpb {
        s
    } else if t.edits.is_empty() {
        let priming = match (e.pre_skip, roll(rd, &t.boxes)?) {
            (Some(p), _) => p as u64,
            (None, Some(r)) if r < 0 => (-(r as i64)) as u64 * 1024 * u64::from(k),
            _ => 0,
        };
        let run = AudioRun {
            at: 0,
            from: priming,
            to: total,
        };
        let runs = if total > priming { vec![run] } else { vec![] };
        (runs, priming, 0, total.saturating_sub(priming))
    } else {
        let tm = edit_list::audio_timing(&samples, &t.edits, t.timescale, movie_ts, rate)?;
        // After the last presented sample (in the media, whatever the runs' order).
        let last = tm.runs.iter().map(|r| r.to).max().unwrap_or(tm.priming);
        let padding = total.saturating_sub(last);
        (tm.runs, tm.priming, padding, tm.frames)
    };
    let mut duration = Rational::zero();
    if trimmed && rate > 0 {
        // At most the track's samples, which are within `i64` ticks.
        duration = Rational::new(presented.min(i64::MAX as u64) as i64, rate as i64)?;
    } else if t.edits.is_empty() && t.timescale > 0 {
        let end = ticks.min(i64::MAX as u64) as i64;
        duration = Rational::new(end, t.timescale as i64)?;
    } else if !t.edits.is_empty() && rate > 0 {
        // `audio_timing` keeps the presented frames within `i64`.
        duration = Rational::new(presented as i64, rate as i64)?;
    }
    let info = AudioTrackInfo {
        codec: AudioCodec::from_fourcc(&e.fourcc),
        fourcc: String::from_utf8_lossy(&e.fourcc).into_owned(),
        sample_rate: rate,
        channels,
        priming: priming.min(u32::MAX as u64) as u32,
        padding: padding.min(u32::MAX as u64) as u32,
        start: runs.first().map_or(0, |r| r.at),
    };
    let track = AudioTrack {
        track: TrackRef(t.id),
        timescale: t.timescale,
        config: e.config,
        samples,
        runs,
        presented,
    };
    Ok(Some((info, track, duration)))
}
