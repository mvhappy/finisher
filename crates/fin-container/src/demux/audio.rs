//! The first audio track of an MP4/MOV file: its rate and channels, and what it presents (spec
//! §10.2, 6C plan Decision 22): an edit list's runs, else everything after the codec's own
//! delay.

use std::io::{Read, Seek};

use fin_core::{CoreError, Rational};
use fin_media::{AudioCodec, AudioTrackInfo};

use super::edit_list::{self, AudioRun};
use super::reader::{Reader, be_u32};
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

/// The audio track `t` of `samples` (in a movie of `movie_ts`): its info, the track, and the
/// movie duration it presents. `None` without a sample description.
pub(super) fn track<R: Read + Seek>(
    rd: &mut Reader<R>,
    t: &Trak,
    samples: Vec<Sample>,
    movie_ts: u32,
) -> Result<Option<(AudioTrackInfo, AudioTrack, Rational)>, CoreError> {
    let Some(stsd) = t.boxes.stsd else {
        return Ok(None);
    };
    let e = codec_config::entry(rd, &stsd, false, 6)?;
    let (channels, rate) = e.audio.unwrap_or((0, 0));
    // The sample entry's rate, else the AAC config's; the media timescale only as a last
    // resort (a time unit, which a file may set to anything).
    let rate = Some(rate)
        .filter(|r| *r > 0)
        .or_else(|| match &e.config {
            CodecConfig::Aac { esds } => aac::sample_rate(esds),
            _ => None,
        })
        .unwrap_or(t.timescale);
    let to_samples =
        |ticks: u64| (ticks as u128 * rate as u128 / t.timescale.max(1) as u128) as u64;
    let ticks: u64 = samples.iter().map(|s| s.duration as u64).sum();
    let total = to_samples(ticks);
    // Without an edit list, everything after the codec's own delay is presented.
    let (runs, priming, padding, presented) = if t.edits.is_empty() {
        let priming = match (e.pre_skip, roll(rd, &t.boxes)?) {
            (Some(p), _) => p as u64,
            (None, Some(r)) if r < 0 => (-(r as i64)) as u64 * 1024,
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
    if t.edits.is_empty() && t.timescale > 0 {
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
