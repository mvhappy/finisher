//! `media.look` v1 (spec §3.3; plan 6A Task 11): for each time, `begin {item: i}`, the plan
//! (`eval_frame` over the snapshot, with the worker's measurer), its BLAKE3 against the plan
//! sample (`PLAN_MISMATCH` on any difference or a missing sample), a GPU render over the
//! worker's sources, the PNG in `out/`, then `item {item: i, value: LookFrame}`. The result is
//! a [`LookResult`]. A cancel is seen between frames. Under `--replay --reference` the frames
//! are drawn by the CPU reference compositor over the same pictures and no GPU is opened (its
//! `adapter` is [`reference_adapter`]).

use fin_compositor::{AdapterChoice, AdapterSummary, Compositor, Gpu, GpuRequest, RenderOutput};
use std::time::Instant;

use fin_core::eval::{FramePlan, eval_frame};
use fin_core::events::payloads::{AdapterPick, AdapterPinSource, RenderPhase};
use fin_jobs::worker::JobCtx;
use fin_jobs::{JobError, StartJob};
use fin_media::Size;
use fin_media::jobs::{
    GpuAdapter, JobSnapshot, LayerReads, LookFrame, LookParams, LookResult, LookSkipped, LookStats,
    SVG_CHECKS_FILE, TEMPLATE_CHECKS_FILE,
};
use serde_json::{Value, json};

use super::diag::{self, JobFacts};
use super::inputs::{self, MANIFEST_CAP, SNAPSHOT_CAP};
use super::lottie_sizes::SizeAsk;
use super::pictures::{Checks, Pictures};
use super::sources::{Sources, micros_since};
use super::{GpuState, Warm, job_error};

/// BLAKE3 of the plan's compact JSON (plan 6A Decision 4), lowercase hex.
pub fn plan_hash(plan: &FramePlan) -> String {
    let json = serde_json::to_string(plan).expect("a plan serialises");
    blake3::hash(json.as_bytes()).to_hex().to_string()
}

pub(super) fn adapter(a: AdapterSummary) -> GpuAdapter {
    GpuAdapter {
        backend: a.backend,
        device_type: a.device_type,
        name: a.name,
        vendor: a.vendor,
        device: a.device,
        driver_major: a.driver_major,
        software: a.software,
        adapters_seen: a.adapters_seen,
        pick: a.pick,
        pinned: a.pinned,
        pin_source: a.pin_source,
        driver_id: Some(a.driver_id),
    }
}

/// The CPU reference's frame (`--replay --reference`, a test-hooks build's: the reference
/// compositor is test-only, spec §13.2).
#[cfg(feature = "test-hooks")]
fn reference_render(plan: &FramePlan, pics: &mut Pictures<'_>, size: Size) -> RenderOutput {
    fin_compositor::reference::render(plan, pics, size)
}

#[cfg(not(feature = "test-hooks"))]
fn reference_render(_: &FramePlan, _: &mut Pictures<'_>, _: Size) -> RenderOutput {
    unreachable!("`--reference` is refused by a build without test hooks")
}

/// What a `--reference` look names as its adapter: the CPU reference compositor, no GPU.
fn reference_adapter() -> GpuAdapter {
    GpuAdapter {
        backend: "reference".into(),
        device_type: "cpu".into(),
        name: "CPU reference".into(),
        vendor: 0,
        device: 0,
        driver_major: None,
        software: true,
        adapters_seen: 0,
        pick: AdapterPick::Software,
        pinned: false,
        pin_source: AdapterPinSource::None,
        driver_id: None,
    }
}

/// The worker's GPU, made on first use: `FIN_GPU` picks the backend family and
/// `FIN_GPU_ADAPTER` the adapter (`finisherd` sets it from its first capability answer).
pub(super) fn gpu(warm: &mut Warm) -> Result<&mut GpuState, JobError> {
    open_gpu(warm, false)
}

/// [`gpu`], with `probe` the capability probe's: without a pin, the best of up to three
/// enumerations, so one that dropped the dGPU does not become the pin. A GPU this worker
/// opened without a pin or probe (a look before the capabilities) is replaced by the probe's.
pub(super) fn open_gpu(warm: &mut Warm, probe: bool) -> Result<&mut GpuState, JobError> {
    let request = GpuRequest::from_env().map_err(job_error)?;
    let unchosen = |s: &GpuState| s.gpu.info().pin_source == AdapterPinSource::None;
    let probing = probe && request.pin.is_none() && request.choice != AdapterChoice::Software;
    if probing && warm.gpu.as_ref().is_some_and(unchosen) {
        warm.gpu = None;
    }
    if warm.gpu.is_none() {
        let gpu = Gpu::open(request, probing).map_err(job_error)?;
        let compositor = Compositor::new(&gpu);
        warm.gpu = Some(GpuState { gpu, compositor });
        warm.bind_adapter();
    }
    Ok(warm.gpu.as_mut().expect("just made"))
}

pub(super) fn mismatch(t: fin_core::Rational, want: Option<&str>, got: &str) -> JobError {
    let reason = if want.is_some() { "hash" } else { "noSample" };
    JobError::new(
        "PLAN_MISMATCH",
        format!("the worker's plan at {t} differs from the host's ({reason})"),
    )
    .with_details(json!({ "at": t, "reason": reason, "want": want, "got": got }))
}

pub fn run(job: &StartJob, ctx: &mut JobCtx<'_>, warm: &mut Warm) -> Result<Value, JobError> {
    let mut params: LookParams = serde_json::from_value(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    params.check().map_err(job_error)?;
    // The kind's `prepare` computes the samples from the snapshot it writes and returns them as
    // `extra.planSamples`: those win over any in the params (a submitter's are refused at
    // submit; `--replay` has no `extra` and reads the ones `in/params.json` carries).
    if let Some(samples) = job.extra.as_ref().and_then(|e| e.get("planSamples")) {
        params.plan_samples = serde_json::from_value(samples.clone())
            .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("extra.planSamples: {e}")))?;
    }
    let dir = inputs::job_dir(ctx)?;
    let snapshot: JobSnapshot = inputs::read_json(ctx, &dir, "in/snapshot.json", SNAPSHOT_CAP)?;
    let manifest = super::bound::manifest_and_inputs(ctx, &dir, warm)?;
    // The passing `media.svgCheck`s of the manifest's SVG assets (6D Decision 13): none
    // listed, none drawn.
    // And of its template assets (landing review of b8cbee63, S1): a template is loaded only
    // with a passing check of the bytes read.
    let checks = Checks {
        svgs: inputs::read_json_if_granted(ctx, &dir, SVG_CHECKS_FILE, MANIFEST_CAP)?
            .unwrap_or_default(),
        templates: inputs::read_json_if_granted(ctx, &dir, TEMPLATE_CHECKS_FILE, MANIFEST_CAP)?
            .unwrap_or_default(),
        // `--replay` has no host: the job directory's list is what the look drew with (the host
        // records each answer there, `template-size-wait.ts`).
        sizes: if warm.replay {
            SizeAsk::default()
        } else {
            SizeAsk::host(ctx)
        },
    };
    inputs::out_dir(ctx, &dir)?;
    warm.fonts.set(&manifest.fonts, warm.sources.inputs());
    warm.sources.forget_failures();
    let device_reused = warm.gpu.is_some();
    let on_reference = warm.reference;
    if !on_reference {
        gpu(warm)?;
    }
    let mut stats = LookStats {
        device_reused,
        worker_jobs: warm.jobs,
        ..LookStats::default()
    };
    let diagnostics = ctx.diagnostics();
    let gpu_info = warm.gpu.as_ref().map(|s| s.gpu.info());
    let backend = gpu_info
        .as_ref()
        .map_or("reference", |a| a.backend.as_str())
        .to_string();
    let rate = snapshot
        .project
        .timelines
        .iter()
        .find(|t| t.id == params.timeline)
        .map(|t| t.rate);
    let (mut first_decode, mut first_decode_hw) = (None, None);
    let mut render_micros = 0u64;
    let mut frames = Vec::with_capacity(params.at.len());
    let mut skipped = Vec::new();
    for (i, &t) in params.at.iter().enumerate() {
        if ctx.cancelled().is_some() {
            return Err(JobError::cancelled());
        }
        let item = i.to_string();
        ctx.begin(&item);
        let plan = eval_frame(
            &snapshot.project,
            &params.timeline,
            t,
            Some(warm.fonts.measurer()),
        )
        .map_err(job_error)?;
        let hash = plan_hash(&plan);
        let want = params.sample(t).map(|s| s.blake3.as_str());
        if want != Some(hash.as_str()) {
            return Err(mismatch(t, want, &hash));
        }
        let size = params
            .effective_size(Size::new(plan.resolution.width, plan.resolution.height))
            .map_err(job_error)?;
        let mut pics = Pictures::new(
            Sources::new(&manifest, &mut warm.sources, &warm.backends),
            &warm.fonts,
            &snapshot.project,
            &mut warm.pictures,
            &checks,
            size,
            plan.resolution,
        );
        pics.sources.reads = LayerReads::look(params.originals);
        let started = Instant::now();
        let rendered = match warm.gpu.as_mut() {
            Some(state) if !on_reference => {
                state.compositor.render(&state.gpu, &plan, &mut pics, size)
            }
            _ => Ok(reference_render(&plan, &mut pics, size)),
        };
        // A caption whose glyphs are not the plan's fails the look (6D Decision 18).
        if let Some(mut e) = pics.take_fatal() {
            e.details["at"] = json!(t);
            return Err(job_error(e));
        }
        let src = &mut pics.sources;
        let frame_micros = micros_since(started);
        let (source, proxy_fallbacks, notices) = (
            src.source(),
            std::mem::take(&mut src.fallbacks),
            std::mem::take(&mut src.notices),
        );
        stats.sources_opened += src.opened;
        stats.sources_reused += src.reused;
        if first_decode.is_none() {
            (first_decode, first_decode_hw) = (src.first_decode, src.first_decode_hw);
        }
        if diagnostics && rendered.is_ok() {
            // Decode happens inside `render` (the compositor asks the sources for each layer);
            // composite is the rest, less the readback.
            let decode: u64 = src.decodes.iter().map(|d| d.1).sum();
            let readback = warm
                .gpu
                .as_ref()
                .filter(|_| !on_reference)
                .map_or(0, |s| s.compositor.last_readback_micros());
            let composite = frame_micros.saturating_sub(decode).saturating_sub(readback);
            for &(backend, micros) in &src.decodes {
                warm.render_stats
                    .record(RenderPhase::Decode, backend, micros);
            }
            warm.render_stats
                .record(RenderPhase::Composite, &backend, composite);
            warm.render_stats
                .record(RenderPhase::Readback, &backend, readback);
            render_micros += frame_micros;
        }
        let rendered = match rendered {
            Ok(r) => r,
            Err(e) => {
                // A device that failed is not kept for the next job.
                if e.code.starts_with("GPU_") {
                    warm.gpu = None;
                }
                return Err(job_error(e));
            }
        };
        // A cancel that cut a layer's decode short is the job's, not the layer's (#555).
        if rendered.skipped.iter().any(|s| s.code == "JOB_CANCELLED") {
            return Err(JobError::cancelled());
        }
        let file = params.file_name(i);
        inputs::write_png(
            &dir,
            &file,
            size.width,
            size.height,
            &rendered.rgba8,
            !warm.replay,
        )?;
        skipped.extend(rendered.skipped.into_iter().map(|s| LookSkipped {
            at: t,
            item: s.item,
            kind: s.kind,
            code: s.code,
            details: s.details,
            drawn: s.drawn,
        }));
        let frame = LookFrame {
            at: t,
            file,
            width: size.width,
            height: size.height,
            plan: hash,
            source,
            proxy_fallbacks,
            notices,
        };
        ctx.item(
            &item,
            Some(serde_json::to_value(&frame).expect("a frame serialises")),
        );
        frames.push(frame);
    }
    // The decoder that opened (a hardware one that failed to open gave way to the next), never
    // the first candidate's word (#133; as `media.render`'s `job.done.media.hw`).
    let hw = first_decode_hw.unwrap_or(false);
    if diagnostics {
        stats.media = Some(diag::job_media(&JobFacts {
            frames: &frames,
            decode: first_decode,
            hw,
            rate,
            render_micros,
            sources_opened: stats.sources_opened,
            sources_reused: stats.sources_reused,
        }));
    }
    let adapter = gpu_info.map_or_else(reference_adapter, adapter);
    let result = LookResult {
        frames,
        skipped,
        adapter,
        stats,
        // The host's to say (the snapshot its `prepare` read, #688).
        rev: None,
    };
    Ok(serde_json::to_value(result).expect("a result serialises"))
}
