//! `media.shaderCache` v1 (sp6 §26.7 answer 8): a fresh adapter (never the warm worker's, but the
//! one `FIN_GPU` and `FIN_GPU_ADAPTER` name, as a look's: the cache is the pinned GPU's), the
//! compositor's synthetic warm-up (`Compositor::warm`), then the adapter ended before the
//! answer, so a driver that writes its shader cache from a background queue (Mesa) has flushed
//! it into the place `finisherd`'s environment names (the job's `out/`). No input is read.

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
    let gpu = Gpu::from_env(false).map_err(job_error)?;
    let mut compositor = Compositor::new(&gpu);
    let pipelines = compositor.warm(&gpu).map_err(job_error)?;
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
