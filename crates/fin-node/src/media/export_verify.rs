//! The host's demux of an export a render worker wrote, held against the worker's report
//! (`checkExportOutput`, plan 6E Task 13, Decision 15; module docs of `export_check.rs`). No napi
//! here: `tests/export_check.rs` includes this file.
//!
//! The demux runs in `finisherd` on a file another process wrote, so it expands at most the
//! in-process probe's samples a track (`fin_probe::IN_PROCESS_MAX_SAMPLES`, #778): the frame
//! count, the first frame's time and the shown duration are read from the presented frames, which
//! need the tables expanded. A file over the limit is refused before they are, as a failed export
//! (`PLAN_MISMATCH {what: container, actual: MEDIA_LIMIT, limit, max}`), never a parse that
//! allocates with the worker's tables.

use std::io::BufReader;

use fin_container::Limits;
use fin_container::demux::Demuxer;
use fin_core::{CoreError, Rational};
use fin_media::jobs::ExportReport;
use serde_json::{Value, json};

type Res<T> = std::result::Result<T, CoreError>;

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

/// What the host's demux of an export may expand (module docs).
fn limits() -> Limits {
    Limits {
        max_samples: fin_probe::IN_PROCESS_MAX_SAMPLES,
        ..Limits::default()
    }
}

/// A demux's refusal of the export as the check's: `PLAN_MISMATCH {what: container}`, with the
/// container's limit and its maximum when one refused it.
fn refused(e: CoreError) -> CoreError {
    let mut m = mismatch("container", json!("mp4"), json!(e.code));
    if e.code == "MEDIA_LIMIT" {
        for k in ["limit", "max", "value"] {
            if let Some(v) = e.details.get(k) {
                m.details[k] = v.clone();
            }
        }
        m = m.with_fix(format!(
            "export a shorter range: the host checks an export of at most {} frames (and audio \
             packets) a track; report it if the range is shorter (nothing was committed)",
            fin_probe::IN_PROCESS_MAX_SAMPLES
        ));
    }
    m
}

/// The checks of `checkExportOutput` (module docs).
pub fn check(path: &std::path::Path, report: &ExportReport, cap: u64) -> Res<()> {
    let file = fin_shm::checked_open(path, cap)?;
    let size = file
        .metadata()
        .map_err(|e| CoreError::new("IO_ERROR", e.to_string()))?
        .len();
    same("bytes", report.bytes, size)?;
    let demux = Demuxer::open(BufReader::new(file), &limits()).map_err(refused)?;
    let info = demux.info();
    let (Some(v), Some(a), Some(ai)) = (demux.video(), demux.audio(), info.audio.as_ref()) else {
        return Err(mismatch(
            "tracks",
            json!(["video", "audio"]),
            json!([demux.video().is_some(), demux.audio().is_some()]),
        ));
    };
    same("tracks", 0, info.ignored.len())?;
    same("videoCodec", report.video.codec, v.params.codec)?;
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
    same("audioCodec", report.audio.codec, ai.codec)?;
    same(
        "audioFormat",
        (report.audio.rate, report.audio.channels),
        (ai.sample_rate, ai.channels),
    )?;
    same("audioFormat", ai.sample_rate, a.timescale)?;
    let total: u64 = (0..a.sample_count())
        .filter_map(|i| a.sample(i))
        .map(|s| u64::from(s.duration))
        .sum();
    let presented = total.saturating_sub(u64::from(ai.priming) + u64::from(ai.padding));
    same("samples", report.verify.samples, presented)
}
