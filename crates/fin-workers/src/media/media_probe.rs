//! `media.probe` v1 (readiness audit MEDIAIO-2 part 2, `fin_media::jobs::media_probe`): the
//! shallow probe of one file whose tables are over the in-process limit, **cold and
//! single-use** (a warm worker refuses it), under an address-space limit set before the input is
//! opened ([`ADDRESS_SPACE`], as `media.svgCheck`'s), at the worker's sample limit
//! (`fin_probe::WORKER_MAX_SAMPLES`; past it `MEDIA_LIMIT`).
//!
//! The file is the job's one input: a library file (`params.file`) through its library's binding
//! and `fin-library`'s opener with the catalogue's `Expect`, any other file as the input
//! `asset:probe` through the binding's no-follow opener (the host checked its content against
//! `params.fingerprint` when it bound it). The probe reads that handle alone; a fingerprint other
//! than the params' is `FILE_CHANGED`. The answer is the `Probe`, as `asset.probe` answers it.
//!
//! `media.exportCheck` v1 (#778, [`run_export_check`]) is its sibling, cold and single-use under
//! the same address-space limit: `checkExportOutput`'s check of an export over the in-process
//! limit (`fin_probe::check_export`) at the worker's sample limit (as `media.probe`), of the input
//! `asset:probe`, whose fingerprint must be the params'. The answer is `null`, or the check's
//! refusal (`PLAN_MISMATCH {reason: exportReport}`).

use std::fs::File;
use std::path::Path;

use fin_jobs::worker::JobCtx;
use fin_jobs::{JobError, StartJob};
use fin_library::{Expect, OpenError, RawRel, open_for_read};
use fin_media::jobs::{ExportCheckParams, MediaProbeParams, media_probe_input};
use serde_json::{Value, json};

use super::bound::{Inputs, unbound};
use super::{Warm, inputs, job_error};

/// The address space the probe may map (Linux `RLIMIT_AS`), checked against the owner's 16 Mi cap
/// (#224): a cold worker reading the worst shapes at it (two tracks of 16 Mi samples in an MP4's
/// tables, a fragmented MP4, a WebM; an MP4's tables written out sample by sample) maps at most
/// 2,863 MiB at its peak, a cold `library.probe` worker reading them all 2,930 MiB
/// (`tests/media_probe_cap.rs`, release; glibc remaps a large reallocation rather than copying
/// it), so 4 GiB leaves over 1.1 GiB to spare. `library.probe` sets it too. Past it an allocation
/// fails and the worker aborts, which the host reports as `MEDIA_LIMIT {reason: memory}` (a
/// library probe isolates the file as `POISON_ITEM`).
pub const ADDRESS_SPACE: u64 = 4 << 30;

pub fn run(job: &StartJob, ctx: &mut JobCtx<'_>, w: &Warm, warm: bool) -> Result<Value, JobError> {
    if warm {
        return Err(JobError::new(
            "JOB_KIND_UNKNOWN",
            "media.probe runs only in a cold, single-use worker",
        ));
    }
    let p: MediaProbeParams = serde_json::from_value(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    p.check().map_err(job_error)?;
    super::svg_check::limit_address_space(ADDRESS_SPACE)?;
    let dir = inputs::job_dir(ctx)?;
    let bound = Inputs::load(ctx, &dir, w.binding.clone())?;
    let (mut file, display) = match &p.file {
        Some(f) => {
            let rel: RawRel = serde_json::from_value(f.rel.clone()).map_err(|_| {
                JobError::new(
                    "JOB_PARAMS_INVALID",
                    "params.file.rel: not fin-library's wire form",
                )
                .with_details(json!({ "field": "file.rel" }))
            })?;
            let (root, expect, hydrate) = match bound.library(&f.input) {
                Ok(place) => place,
                Err("unboundInput") => return Err(unbound(&f.input)),
                Err(why) => {
                    return Err(JobError::new(
                        "FILE_NOT_FOUND",
                        format!("library {}'s file is not on this machine", f.library),
                    )
                    .with_details(json!({ "library": f.library, "reason": why })));
                }
            };
            let expect: Expect = serde_json::from_value(expect.clone()).map_err(|_| {
                JobError::new(
                    "JOB_INPUT_INVALID",
                    "the binding's expect is not fin-library's",
                )
                .with_details(json!({ "file": fin_media::jobs::BINDING_FILE }))
            })?;
            let file = open_for_read(root, &rel, &expect, hydrate).map_err(refused)?;
            (file, root.to_path_buf())
        }
        None => bound_file(&bound)?,
    };
    if ctx.cancelled().is_some() {
        return Err(JobError::cancelled());
    }
    let probed = probe(&mut file, &display, p.hash).map_err(job_error)?;
    if probed.fingerprint != p.fingerprint {
        return Err(JobError::new(
            "FILE_CHANGED",
            "the file is not the content the probe was asked for",
        )
        .with_details(json!({ "expected": p.fingerprint, "actual": probed.fingerprint })));
    }
    serde_json::to_value(probed).map_err(|e| JobError::new("INTERNAL", e.to_string()))
}

/// The input `asset:probe` through the binding's no-follow opener, and its path.
fn bound_file(bound: &Inputs) -> Result<(File, std::path::PathBuf), JobError> {
    let input = bound
        .file(&media_probe_input())
        .map_err(|why| absent(why.unwrap_or("notFound")))?;
    let file = input.open().map_err(|r| absent(r.reason))?;
    Ok((file, input.path().into()))
}

/// `media.exportCheck` v1 (module docs).
pub fn run_export_check(
    job: &StartJob,
    ctx: &mut JobCtx<'_>,
    w: &Warm,
    warm: bool,
) -> Result<Value, JobError> {
    if warm {
        return Err(JobError::new(
            "JOB_KIND_UNKNOWN",
            "media.exportCheck runs only in a cold, single-use worker",
        ));
    }
    let p: ExportCheckParams = serde_json::from_value(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    p.check().map_err(job_error)?;
    super::svg_check::limit_address_space(ADDRESS_SPACE)?;
    let dir = inputs::job_dir(ctx)?;
    let bound = Inputs::load(ctx, &dir, w.binding.clone())?;
    let (mut file, _) = bound_file(&bound)?;
    let io = |e: std::io::Error| JobError::new("ASSET_UNREADABLE", e.to_string());
    let meta = fin_probe::FileMeta::of(&file.metadata().map_err(io)?);
    let fingerprint = fin_probe::fingerprint_reader(&mut file, meta).map_err(io)?;
    if fingerprint != p.fingerprint {
        return Err(JobError::new(
            "FILE_CHANGED",
            "the export is not the content the check was asked for",
        )
        .with_details(json!({ "expected": p.fingerprint, "actual": fingerprint })));
    }
    if ctx.cancelled().is_some() {
        return Err(JobError::cancelled());
    }
    fin_probe::check_export(
        &mut file,
        meta.size,
        &p.expect,
        fin_probe::WORKER_MAX_SAMPLES,
    )
    .map_err(job_error)?;
    Ok(Value::Null)
}

fn probe(
    file: &mut File,
    path: &Path,
    hash: bool,
) -> Result<fin_probe::Probe, fin_core::CoreError> {
    fin_probe::probe_file_in_worker(
        file,
        path,
        hash.then_some(fin_probe::CONTENT_HASH_MAX_BYTES),
    )
}

/// The file as the binding refused it: `FILE_CHANGED` when its content or facts are no longer
/// what the host bound, else `FILE_NOT_FOUND` with the reason.
fn absent(reason: &str) -> JobError {
    let code = if reason == "changed" {
        "FILE_CHANGED"
    } else {
        "FILE_NOT_FOUND"
    };
    JobError::new(code, "the file to probe is not the one the host bound")
        .with_details(json!({ "reason": reason }))
}

/// A library file `fin-library`'s opener refused, as `media.proxy` words it.
fn refused(e: OpenError) -> JobError {
    let code = match &e {
        OpenError::CloudOnly => "FILE_CLOUD_ONLY",
        OpenError::Changed => "FILE_CHANGED",
        OpenError::NotFound => "FILE_NOT_FOUND",
        OpenError::Escapes | OpenError::NameSurrogate => "INVALID_PATH",
        OpenError::Io(io) if io.kind() == std::io::ErrorKind::NotFound => "FILE_NOT_FOUND",
        OpenError::Io(_) => "ASSET_UNREADABLE",
    };
    JobError::new(code, e.to_string())
}
