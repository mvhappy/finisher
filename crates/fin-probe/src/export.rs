//! An export a render worker wrote, held against the worker's report (`checkExportOutput`, plan
//! 6E Task 13, Decision 15): the size, one video and one audio track and nothing else, the
//! codecs, the coded size, the frame count and the video's duration, the audio's rate and
//! channels and the samples presented after its priming and padding. A difference is
//! `PLAN_MISMATCH {reason: exportReport, what, expected, actual}`: the worker answered about
//! another file than the one it wrote.
//!
//! The frame count, the first frame's time and the shown duration are read from the presented
//! frames, which need the video's table expanded, so the demux runs under a sample limit its
//! caller gives (#778): `finisherd` checks in process at [`crate::IN_PROCESS_MAX_SAMPLES`] and
//! hands a file over it to the cold `media.exportCheck` worker, which checks at
//! [`crate::CONTAINER_MAX_SAMPLES`]. A file over the limit is `PLAN_MISMATCH {what: container,
//! actual: MEDIA_LIMIT, limit, max, value}`, refused before its tables are expanded.

use std::io::{BufReader, Read, Seek};

use fin_container::Limits;
use fin_container::demux::Demuxer;
use fin_core::{CoreError, Rational};
use fin_media::jobs::ExportExpect;
use serde_json::{Value, json};

type Res<T> = Result<T, CoreError>;

fn mismatch(what: &str, expected: Value, actual: Value) -> CoreError {
    CoreError::new(
        "PLAN_MISMATCH",
        format!("the exported file's {what} is not what the worker reported"),
    )
    .with_details(
        json!({ "reason": "exportReport", "what": what, "expected": expected, "actual": actual }),
    )
    .with_fix("run the export again; report it if it repeats (nothing was committed)")
}

fn same<T: PartialEq + serde::Serialize>(what: &str, want: T, got: T) -> Res<()> {
    if want == got {
        Ok(())
    } else {
        Err(mismatch(what, json!(want), json!(got)))
    }
}

/// A demux's refusal of the export as the check's: `PLAN_MISMATCH {what: container}`, with the
/// container's `limit`, `max` and `value` when a limit refused it.
fn refused(e: CoreError) -> CoreError {
    let mut m = mismatch("container", json!("mp4"), json!(e.code));
    if e.code == "MEDIA_LIMIT" {
        for k in ["limit", "max", "value"] {
            if let Some(v) = e.details.get(k) {
                m.details[k] = v.clone();
            }
        }
        m = m.with_fix(
            "export a shorter range: the export has more frames or audio packets a track than \
             its check reads (details.max); report it if the range is short (nothing was \
             committed)",
        );
    }
    m
}

/// Whether `e` is [`check_export`]'s refusal of a file by a container limit derived from
/// `max_samples` (`maxSamples`, `maxPresentedFrames`, `maxEditWork`) at that limit, with the value
/// the file declared, in samples a track (`maxEditWork` counts two a sample).
pub fn export_limit(e: &CoreError, max_samples: u32) -> Option<u64> {
    let d = &e.details;
    if e.code != "PLAN_MISMATCH" || d["what"] != "container" || d["actual"] != "MEDIA_LIMIT" {
        return None;
    }
    let scale = match d["limit"].as_str()? {
        "maxSamples" | "maxPresentedFrames" => 1,
        "maxEditWork" => 2,
        _ => return None,
    };
    (d["max"].as_u64()? == scale * u64::from(max_samples))
        .then(|| d["value"].as_u64().unwrap_or(0).div_ceil(scale))
}

/// The checks (module docs) of the export `r` of `size` bytes against what its report says
/// (`ExportExpect::from(&report)`), expanding at most `max_samples` samples a track.
pub fn check_export<R: Read + Seek>(
    r: R,
    size: u64,
    report: &ExportExpect,
    max_samples: u32,
) -> Res<()> {
    same("bytes", report.bytes, size)?;
    let limits = Limits {
        max_samples,
        ..Limits::default()
    };
    let demux = Demuxer::open(BufReader::new(r), &limits).map_err(refused)?;
    let info = demux.info();
    let (Some(v), Some(a), Some(ai)) = (demux.video(), demux.audio(), info.audio.as_ref()) else {
        return Err(mismatch(
            "tracks",
            json!(["video", "audio"]),
            json!([demux.video().is_some(), demux.audio().is_some()]),
        ));
    };
    same("tracks", 0, info.ignored.len())?;
    same("videoCodec", report.video_codec, v.params.codec)?;
    same("size", report.size, v.coded)?;
    let frames = v.table.len() as u64;
    same("frames", report.frames, frames)?;
    same("frames", report.frames, v.sample_count() as u64)?;
    let ts = i64::from(v.table.timescale());
    let start = v.table.frames().first().map_or(0, |f| f.pts);
    let shown = Rational::new(v.table.end_ticks() - start, ts)
        .map_err(|e| mismatch("duration", json!(report.duration), json!(e.code)))?;
    same("start", 0, start)?;
    same("duration", report.duration, shown)?;
    same("audioCodec", report.audio_codec, ai.codec)?;
    same(
        "audioFormat",
        (report.rate, report.channels),
        (ai.sample_rate, ai.channels),
    )?;
    same("audioFormat", ai.sample_rate, a.timescale)?;
    let total: u64 = (0..a.sample_count())
        .filter_map(|i| a.sample(i))
        .map(|s| u64::from(s.duration))
        .sum();
    let presented = total.saturating_sub(u64::from(ai.priming) + u64::from(ai.padding));
    same("samples", report.samples, presented)
}
