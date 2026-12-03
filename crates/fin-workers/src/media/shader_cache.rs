//! `media.shaderCache` v1 (sp6 §26.7 answer 8): a fresh adapter (never the warm worker's, but the
//! one `FIN_GPU` and `FIN_GPU_ADAPTER` name, as a look's: the cache is the pinned GPU's), the
//! compositor's synthetic warm-up (`Compositor::warm`), then the adapter ended before the
//! answer, so a driver that writes its shader cache from a background queue (Mesa) has flushed
//! it into the place `finisherd`'s environment names (the job's `out/`). No input is read.
//!
//! `fin-workers media --metal-archive <file>` ([`record_main`], macOS, 7C Task 21): the same
//! warm-up, recorded into Finisher's own Metal shader archive (`fin_compositor::metal_archive`)
//! written to `<file>`, and the job's answer printed on stdout. `finisherd` runs it unconfined,
//! not as a job: Metal builds an archive in the user's `com.apple.gpuarchiver`, found through
//! `com.apple.bsd.dirhelper`, neither of which the `worker` profile grants. It reads no input
//! and takes no other argument, so only Finisher's own pipelines reach the archive. It fails,
//! keeping no file, when the device cannot open what it wrote as a library (a paravirtual GPU).

use std::path::Path;

use fin_compositor::{Compositor, Gpu};
use fin_jobs::{JobError, StartJob};
use fin_media::RENDER_VERSION;
use fin_media::jobs::{ShaderCacheParams, ShaderCacheResult};
use serde_json::Value;

use super::job_error;
use super::look::adapter;

pub fn run(job: &StartJob) -> Result<Value, JobError> {
    serde_json::from_value::<ShaderCacheParams>(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    let result = warm_up(None)?;
    serde_json::to_value(result).map_err(|e| JobError::new("INTERNAL", e.to_string()))
}

/// The warm-up on a fresh adapter, recorded into a Metal shader archive at `record` when given.
fn warm_up(record: Option<&Path>) -> Result<ShaderCacheResult, JobError> {
    let archive = |e: String| JobError::new("INTERNAL", format!("the Metal shader archive: {e}"));
    let gpu = Gpu::from_env(false).map_err(job_error)?;
    if record.is_some() {
        gpu.record_metal_archive().map_err(archive)?;
    }
    let mut compositor = Compositor::new(&gpu);
    let pipelines = compositor.warm(&gpu).map_err(job_error)?;
    if let Some(path) = record {
        gpu.save_metal_archive(path).map_err(archive)?;
        // A worker opens the file as a library and as a binary archive; not every Metal device
        // writes one it can read back as a library (a virtual machine's paravirtual GPU answers
        // "Invalid library file"). Such a file is removed and the recording fails, so nothing is
        // published and workers compile from source, as without an archive (#876, #228).
        if let Err(e) = gpu.use_metal_archive(path) {
            #[allow(clippy::disallowed_methods)]
            // `clippy-allow.json`: finisherd's file, not a library path.
            let _ = std::fs::remove_file(path);
            return Err(archive(format!(
                "this Metal device cannot read back the archive it wrote ({e}); none is kept"
            )));
        }
    }
    let info = gpu.info();
    let result = ShaderCacheResult {
        pipelines: u32::try_from(pipelines).unwrap_or(u32::MAX),
        mesa: info.mesa,
        adapter: adapter(info),
        worker_version: env!("CARGO_PKG_VERSION").to_string(),
        render_version: RENDER_VERSION,
        shader_digest: fin_compositor::shader_digest().to_string(),
    };
    drop(compositor);
    drop(gpu);
    Ok(result)
}

/// `media --metal-archive <file>` (macOS): `<file>` an absolute path that does not exist yet, in an
/// existing directory. Exit 0 with the answer as one JSON line on stdout, 1 with the error on
/// stderr, 2 for a bad command line.
#[cfg(target_os = "macos")]
pub fn record_main(args: &[String]) -> i32 {
    let [file] = args else {
        eprintln!("fin-workers: media --metal-archive takes one file");
        return 2;
    };
    let path = Path::new(file);
    #[allow(clippy::disallowed_methods)]
    // `clippy-allow.json`: finisherd's file, not a library path.
    if !path.is_absolute() || path.symlink_metadata().is_ok() {
        eprintln!("fin-workers: --metal-archive needs an absolute path that does not exist");
        return 2;
    }
    match warm_up(Some(path)) {
        Ok(r) => match serde_json::to_string(&r) {
            Ok(line) => {
                println!("{line}");
                0
            }
            Err(e) => {
                eprintln!("fin-workers: {e}");
                1
            }
        },
        Err(e) => {
            eprintln!("fin-workers: {}: {}", e.code, e.message);
            1
        }
    }
}
