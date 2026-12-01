//! `media.shaderCache` v1 (sp6 §26.7 answer 8): a fresh adapter (never the warm worker's, but the
//! one `FIN_GPU` and `FIN_GPU_ADAPTER` name, as a look's: the cache is the pinned GPU's), the
//! compositor's synthetic warm-up (`Compositor::warm`), then the adapter ended before the
//! answer, so a driver that writes its shader cache from a background queue (Mesa) has flushed
//! it into the place `finisherd`'s environment names (the job's `out/`). No input is read.
//! On macOS `finisherd` names a file there instead ([`RECORD_ENV`]): the device records every
//! pipeline the warm-up builds into Finisher's own Metal shader archive, written there before
//! the answer (7C Task 21, `fin_compositor::metal_archive`).

use std::path::PathBuf;

use fin_compositor::{Compositor, Gpu};
use fin_jobs::{JobError, StartJob};
use fin_media::RENDER_VERSION;
use fin_media::jobs::{ShaderCacheParams, ShaderCacheResult};
use serde_json::Value;

use super::job_error;
use super::look::adapter;

/// Where the warm-up writes its Metal shader archive (macOS; set by `finisherd`).
pub const RECORD_ENV: &str = "FIN_METAL_ARCHIVE_OUT";

fn archive_error(e: String) -> JobError {
    JobError::new("INTERNAL", format!("the Metal shader archive: {e}"))
}

pub fn run(job: &StartJob) -> Result<Value, JobError> {
    serde_json::from_value::<ShaderCacheParams>(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    let gpu = Gpu::from_env(false).map_err(job_error)?;
    let record = std::env::var_os(RECORD_ENV)
        .filter(|p| !p.is_empty())
        .map(PathBuf::from);
    if record.is_some() {
        gpu.record_metal_archive().map_err(archive_error)?;
    }
    let mut compositor = Compositor::new(&gpu);
    let pipelines = compositor.warm(&gpu).map_err(job_error)?;
    if let Some(path) = &record {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| archive_error(e.to_string()))?;
        }
        gpu.save_metal_archive(path).map_err(archive_error)?;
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
    serde_json::to_value(result).map_err(|e| JobError::new("INTERNAL", e.to_string()))
}
