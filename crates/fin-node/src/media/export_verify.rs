//! The host's demux of an export a render worker wrote, held against the worker's report
//! (`checkExportOutput`, plan 6E Task 13, Decision 15; module docs of `export_check.rs`;
//! `fin_probe::check_export`). No napi here: `tests/export_check.rs` includes this file.
//!
//! `finisherd` expands at most the in-process probe's samples a track
//! (`fin_probe::IN_PROCESS_MAX_SAMPLES`, #778). A file over it is refused before its tables are
//! expanded and handed to the cold `media.exportCheck` worker, which checks it at the container's
//! default limit (`fin_probe::CONTAINER_MAX_SAMPLES`, what this check read before #778):
//! `MEDIA_LIMIT {inProcessLimit: true, fingerprint, size, limit, max, value}`, as an in-process
//! probe hands a file to `media.probe`. A file that declares more than the worker's limit is
//! refused here as the worker would refuse it (`PLAN_MISMATCH {what: container, actual:
//! MEDIA_LIMIT}` at that limit), and no worker is started.

use fin_core::CoreError;
use fin_media::jobs::{ExportExpect, ExportReport};
use fin_probe::{CONTAINER_MAX_SAMPLES, FileMeta, IN_PROCESS_MAX_SAMPLES};
use serde_json::json;

type Res<T> = std::result::Result<T, CoreError>;

/// The checks of `checkExportOutput` (module docs).
pub fn check(path: &std::path::Path, report: &ExportReport, cap: u64) -> Res<()> {
    let mut file = fin_shm::checked_open(path, cap)?;
    let meta = file
        .metadata()
        .map_err(|e| CoreError::new("IO_ERROR", e.to_string()))?;
    let size = meta.len();
    let Err(mut e) = fin_probe::check_export(
        &mut file,
        size,
        &ExportExpect::from(report),
        IN_PROCESS_MAX_SAMPLES,
    ) else {
        return Ok(());
    };
    let Some(value) = fin_probe::export_limit(&e, IN_PROCESS_MAX_SAMPLES) else {
        return Err(e);
    };
    if value > u64::from(CONTAINER_MAX_SAMPLES) {
        // The worker's refusal, at its limit.
        let scale = if e.details["limit"] == "maxEditWork" {
            2
        } else {
            1
        };
        e.details["max"] = json!(scale * u64::from(CONTAINER_MAX_SAMPLES));
        return Err(e);
    }
    let fingerprint = fin_probe::fingerprint_reader(&mut file, FileMeta::of(&meta))
        .map_err(|e| CoreError::new("IO_ERROR", e.to_string()))?;
    let d = &e.details;
    Err(CoreError::new(
        "MEDIA_LIMIT",
        format!(
            "the export has more than {IN_PROCESS_MAX_SAMPLES} samples a track, more than the \
             server checks in process"
        ),
    )
    .with_details(json!({
        "inProcessLimit": true,
        "fingerprint": fingerprint,
        "size": size,
        "limit": d["limit"],
        "max": d["max"],
        "value": d["value"],
    }))
    .with_fix(
        "the server checks it in a media worker when it commits the export; where none runs, \
         export a shorter range",
    ))
}
