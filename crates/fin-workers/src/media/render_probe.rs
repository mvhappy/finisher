//! `media.testRenderVideo` (`test-hooks` builds only; 6E plan Task 10): runs
//! [`RenderFrames`](super::render_video::RenderFrames) over a `media.render` job's range in a
//! real worker process, so `tests/media_render_video.rs` checks the export's frames before the
//! encoder (Task 11) and the kind (Task 12) exist. Only when every frame rendered does it write
//! each NV12 frame to `out/frame-<n>.nv12` (Y then UV); on any failure `out/` stays empty.
//! `checkManifest: false` skips the manifest's proxy check, so the provider's own guard
//! (`SourceMode::Render`) is tested under a manifest that lists a proxy; `restartAfter: k`
//! renders frames `0..=k`, restarts (as an encoder `Restart` does, Task 11) and renders the
//! whole range again. `encode: true` (Task 11) hands the frames to the export's encode
//! pipeline instead (`render_pipeline::run`, video only, the worker's own encoders) and writes
//! `out/<outName>`; no frame files.

use std::io::Write;

use fin_jobs::worker::JobCtx;
use fin_jobs::{JobError, StartJob};
use fin_media::jobs::{JobSnapshot, MANIFEST_VERSION, RenderManifest, RenderParams};
use serde::Deserialize;
use serde_json::{Value, json};

use super::encode_pipeline::{Track, timing};
use super::inputs::{self, MANIFEST_CAP, SNAPSHOT_CAP};
use super::render_encode::{self, ExportMux, export_config};
use super::render_pipeline::{self, JobCtl, Rendered};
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
    #[serde(default)]
    encode: bool,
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
    if p.encode {
        let r = &p.render;
        let cfg = export_config(
            &r.template,
            frames.viewport.frame,
            frames.range.rate,
            r.purpose,
        )
        .map_err(job_error)?;
        // From what the capability report kept (`extra.avoid`), as the decoders.
        let session = render_encode::open(&cfg, &warm.backends).map_err(job_error)?;
        let (timescale, tick) = timing(frames.range.rate).map_err(job_error)?;
        let mux = ExportMux {
            path: dir.output().join(&r.out_name),
            track: Track {
                timescale,
                tick,
                colour: cfg.colour,
            },
            reserve: ExportMux::reserve_for(frames.frames, None),
            audio: None,
        };
        let mut src = Rendered {
            frames: &mut frames,
            warm,
        };
        let v = render_pipeline::run(&mut src, session, &cfg, &mux, &mut JobCtl(ctx))?;
        return Ok(json!({
            "frames": v.encoded.frames,
            "encoder": v.encoded.entry.name,
            "hw": v.encoded.hw,
            "passes": v.encoded.passes,
            "fellBack": v.encoded.fell_back,
            "maxInFlight": v.max_in_flight,
            "digest": frames.digest(),
            "warnings": frames.warnings(),
        }));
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
