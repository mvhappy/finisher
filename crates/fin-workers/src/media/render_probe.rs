//! `media.testRenderVideo` (`test-hooks` builds only; 6E plan Task 10): runs
//! [`RenderFrames`](super::render_video::RenderFrames) over a `media.render` job's range in a
//! real worker process and, only when every frame rendered, writes each NV12 frame to
//! `out/frame-<n>.nv12` (Y then UV); on any failure `out/` stays empty. The kind itself
//! (`media.render`, `render.rs`) encodes the same frames and answers no frame bytes, so
//! `tests/media_render_video.rs` keeps this probe for what only the frames show: their exact
//! NV12 bytes and digest, `checkManifest: false` (the manifest's proxy check skipped, so the
//! provider's own guard, `SourceMode::Render`, is tested under a manifest that lists a proxy)
//! and `restartAfter: k` (frames `0..=k` rendered, a restart as an encoder `Restart` does, then
//! the whole range again).

use std::io::Write;

use fin_jobs::worker::JobCtx;
use fin_jobs::{JobError, StartJob};
use fin_media::jobs::{JobSnapshot, MANIFEST_VERSION, RenderManifest, RenderParams};
use serde::Deserialize;
use serde_json::{Value, json};

use super::inputs::{self, MANIFEST_CAP, SNAPSHOT_CAP};
use super::render_video::RenderFrames;
use super::{Warm, job_error};

/// The kind's name (never registered by `finisherd`).
pub const KIND: &str = "media.testRenderVideo";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProbeParams {
    render: RenderParams,
    #[serde(default = "yes")]
    check_manifest: bool,
    #[serde(default)]
    restart_after: Option<u64>,
}

fn yes() -> bool {
    true
}

pub fn run(job: &StartJob, ctx: &mut JobCtx<'_>, warm: &mut Warm) -> Result<Value, JobError> {
    let p: ProbeParams = serde_json::from_value(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    p.render.check().map_err(job_error)?;
    let dir = inputs::job_dir(ctx)?;
    let snapshot: JobSnapshot = inputs::read_json(ctx, &dir, "in/snapshot.json", SNAPSHOT_CAP)?;
    let manifest: RenderManifest = inputs::read_json(ctx, &dir, "in/manifest.json", MANIFEST_CAP)?;
    if manifest.version != MANIFEST_VERSION {
        return Err(JobError::new("JOB_INPUT_INVALID", "manifest version"));
    }
    inputs::out_dir(ctx, &dir)?;
    warm.fonts.set(&manifest.fonts);
    warm.sources.forget_failures();
    let samples = p.render.plan_samples.clone();
    let mut frames = if p.check_manifest {
        RenderFrames::new(&p.render, &samples, &snapshot.project, &manifest)?
    } else {
        RenderFrames::without_manifest_check(&p.render, &samples, &snapshot.project, &manifest)?
    };
    if let Some(k) = p.restart_after {
        for n in 0..=k.min(frames.frames.saturating_sub(1)) {
            frames.render(n, warm)?;
        }
        frames.restart();
    }
    let mut out = Vec::new();
    for n in 0..frames.frames {
        if ctx.cancelled().is_some() {
            return Err(JobError::cancelled());
        }
        out.push(frames.render(n, warm)?);
    }
    for (n, f) in out.iter().enumerate() {
        let path = dir.output().join(format!("frame-{n}.nv12"));
        let mut file =
            fin_shm::create_output(&path).map_err(|e| inputs::relative_refusal(&dir, e))?;
        file.write_all(&f.y)
            .and_then(|()| file.write_all(&f.uv))
            .map_err(|e| JobError::new("IO_ERROR", format!("frame {n}: {e}")))?;
    }
    let vp = frames.viewport;
    Ok(json!({
        "frames": frames.frames,
        "frameSize": vp.frame,
        "viewport": { "x": vp.x, "y": vp.y, "width": vp.width, "height": vp.height },
        "digest": frames.digest(),
        "warnings": frames.warnings(),
        "proxied": frames.stats.proxied,
        "fallbacks": frames.stats.fallbacks,
    }))
}
