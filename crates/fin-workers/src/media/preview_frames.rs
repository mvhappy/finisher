//! `media.previewFrames` v1 (6F plan Task 19, Decision 22; spec §12): the look pipeline at a
//! preview size, each frame a lossless WebP in its own `preview` cache entry `out/<key>/`
//! (`fin_media::jobs::preview_frames` has the key, the size and the file name). For each time:
//! `begin {item: i}`, the plan (`eval_frame` over the snapshot, with the worker's measurer), its
//! BLAKE3 against the plan sample (`PLAN_MISMATCH`, as `media.look`), the key computed again
//! from the snapshot's assets (`PLAN_MISMATCH {reason: cacheKey}` when it is not the host's), a
//! GPU render over the worker's sources reading proxies first ([`SourceMode::Look`], 6E Task 10:
//! the look's provider), the WebP and the entry's `meta.json`, then `item {item: i, value:
//! PreviewFrame}`. With `layers`, only those items are drawn, on transparent black, and the
//! WebP's alpha is straight. A cancel is seen between frames.

use std::collections::BTreeMap;
use std::time::Instant;

use fin_compositor::accum::Start;
use fin_core::CoreError;
use fin_core::eval::eval_frame;
use fin_core::events::payloads::JobMedia;
use fin_jobs::worker::JobCtx;
use fin_jobs::{JobError, StartJob};
use fin_media::Size;
use fin_media::cache::{EntryMeta, META_FILE};
use fin_media::jobs::{
    JobSnapshot, LayerReads, LookSkipped, LookStats, PreviewFrame, PreviewFramesParams,
    PreviewFramesResult, SVG_CHECKS_FILE, TEMPLATE_CHECKS_FILE, plan_assets, preview_file_name,
    preview_key_input, preview_size, select_layers,
};
use fin_shm::JobDir;
use serde_json::{Value, json};

use super::diag::{self, RunFacts};
use super::inputs::{self, MANIFEST_CAP, SNAPSHOT_CAP};
use super::look::{adapter, gpu, mismatch, plan_hash};
use super::lottie_sizes::SizeAsk;
use super::pictures::{Checks, Pictures};
use super::proxy::{entry_file, now_ms, write_file};
use super::sources::{SourceMode, Sources, micros_since};
use super::{Warm, job_error};

fn key_mismatch(t: fin_core::Rational, want: &str, got: &str) -> JobError {
    JobError::new(
        "PLAN_MISMATCH",
        format!("the frame at {t} is not the cache entry the host planned (cacheKey)"),
    )
    .with_details(json!({ "at": t, "reason": "cacheKey", "want": want, "got": got }))
}

/// Premultiplied RGBA8 as straight alpha (WebP's), in place: `round(c × 255 / a)`. A colour
/// above its alpha (out-of-gamut source, whose YUV→RGB the accumulation holds above 1.0) clips
/// at 255.
fn unpremultiply(rgba: &mut [u8]) {
    let (pixels, _) = rgba.as_chunks_mut::<4>();
    for px in pixels {
        let a = u32::from(px[3]);
        if a == 0 {
            px[..3].fill(0);
        } else if a < 255 {
            for c in &mut px[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

/// `rgba` as a lossless WebP (`image-webp`'s encoder).
fn webp(size: Size, rgba: &[u8]) -> Result<Vec<u8>, JobError> {
    let mut out = Vec::new();
    image_webp::WebPEncoder::new(&mut out)
        .encode(rgba, size.width, size.height, image_webp::ColorType::Rgba8)
        .map_err(|e| JobError::new("INTERNAL", format!("the WebP encoder refused a frame: {e}")))?;
    Ok(out)
}

/// Writes `out/<key>/<file>` and the entry's `meta.json`.
fn write_entry(
    dir: &JobDir,
    key: &str,
    file: &str,
    bytes: &[u8],
    input: fin_media::cache::KeyInput,
) -> Result<(), JobError> {
    let out = dir.output().join(key);
    fin_shm::create_output_dir(&out).map_err(|e| inputs::relative_refusal(dir, e))?;
    write_file(dir, &out.join(file), bytes).map_err(job_error)?;
    let meta = EntryMeta {
        key: key.to_string(),
        fingerprint: input.fingerprint,
        recipe: input.recipe,
        recipe_version: input.recipe_version,
        params: input.params,
        render_version: input.render_version,
        decoder_class: input.decoder_class,
        encoder: None,
        files: vec![entry_file(dir, &out, file).map_err(job_error)?],
        media: None,
        tone_mapped: None,
        created_at: now_ms(),
    };
    let text = serde_json::to_vec_pretty(&meta)
        .map_err(|e| job_error(CoreError::new("INTERNAL", e.to_string())))?;
    write_file(dir, &out.join(META_FILE), &text).map_err(job_error)
}

pub fn run(job: &StartJob, ctx: &mut JobCtx<'_>, warm: &mut Warm) -> Result<Value, JobError> {
    let mut params: PreviewFramesParams = serde_json::from_value(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    params.check().map_err(job_error)?;
    if let Some(samples) = job.extra.as_ref().and_then(|e| e.get("planSamples")) {
        params.plan_samples = serde_json::from_value(samples.clone())
            .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("extra.planSamples: {e}")))?;
    }
    let dir = inputs::job_dir(ctx)?;
    let snapshot: JobSnapshot = inputs::read_json(ctx, &dir, "in/snapshot.json", SNAPSHOT_CAP)?;
    let manifest = super::bound::manifest_and_inputs(ctx, &dir, warm)?;
    // The passing SVG and template checks, as a look's (none listed, none drawn).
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
    gpu(warm)?;
    let mut stats = LookStats {
        device_reused,
        worker_jobs: warm.jobs,
        ..LookStats::default()
    };
    let known: BTreeMap<String, String> = snapshot
        .project
        .assets
        .values()
        .map(|a| (a.id.clone(), a.fingerprint.clone()))
        .collect();
    let rate = snapshot
        .project
        .timelines
        .iter()
        .find(|t| t.id == params.timeline)
        .map(|t| t.rate);
    let gpu_info = warm.gpu.as_ref().expect("made above").gpu.info();
    let start = if params.layers.is_some() {
        Start::Transparent
    } else {
        Start::OpaqueBlack
    };
    let (mut first_decode, mut first_decode_hw, mut render_micros) = (None, None, 0u64);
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
        let size = preview_size(
            Size::new(plan.resolution.width, plan.resolution.height),
            params.max_side,
        );
        let plan_value = serde_json::to_value(&plan).expect("a plan serialises");
        let input = preview_key_input(
            &hash,
            &plan_assets(&plan_value, &known),
            params.layers.as_deref(),
            size,
        );
        let key = fin_media::cache::CacheKey::compute(&input);
        if key.as_str() != params.keys[i] {
            return Err(key_mismatch(t, &params.keys[i], key.as_str()));
        }
        let drawn = match &params.layers {
            Some(l) => select_layers(&plan, l),
            None => plan,
        };
        let mut pics = Pictures::new(
            Sources::new(&manifest, &mut warm.sources, &warm.backends),
            &warm.fonts,
            &snapshot.project,
            &mut warm.pictures,
            &checks,
            size,
            drawn.resolution,
        );
        // The look's provider: proxies first (6E Task 10's `SourceMode::Look`).
        debug_assert_eq!(pics.sources.mode, SourceMode::Look);
        pics.sources.reads = LayerReads::look(false);
        let state = warm.gpu.as_mut().expect("made above");
        let started = Instant::now();
        let rendered = state
            .compositor
            .render_with(&state.gpu, &drawn, &mut pics, size, start);
        let frame_micros = micros_since(started);
        render_micros += frame_micros;
        let src = &mut pics.sources;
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
        let mut rendered = match rendered {
            Ok(r) => r,
            Err(e) => {
                if e.code.starts_with("GPU_") {
                    warm.gpu = None;
                }
                return Err(job_error(e));
            }
        };
        // A cancel that cut a layer's decode short is the job's, before any entry is written (#555).
        if rendered.skipped.iter().any(|s| s.code == "JOB_CANCELLED") {
            return Err(JobError::cancelled());
        }
        if params.layers.is_some() {
            unpremultiply(&mut rendered.rgba8);
        }
        let file = preview_file_name(t, size, &hash);
        let encoded = webp(size, &rendered.rgba8)?;
        write_entry(&dir, key.as_str(), &file, &encoded, input)?;
        skipped.extend(rendered.skipped.into_iter().map(|s| LookSkipped {
            at: t,
            item: s.item,
            kind: s.kind,
            code: s.code,
            details: s.details,
            drawn: s.drawn,
        }));
        let frame = PreviewFrame {
            at: t,
            key: key.as_str().to_string(),
            file,
            width: size.width,
            height: size.height,
            plan: hash,
            source,
            bytes: encoded.len() as u64,
            render_micros: frame_micros,
            proxy_fallbacks,
            notices,
        };
        ctx.item(
            &item,
            Some(serde_json::to_value(&frame).expect("a frame serialises")),
        );
        frames.push(frame);
    }
    if ctx.diagnostics() {
        stats.media = Some(job_media(
            &frames,
            first_decode,
            first_decode_hw.unwrap_or(false),
            rate,
            render_micros,
            &stats,
        ));
    }
    let result = PreviewFramesResult {
        frames,
        skipped,
        adapter: adapter(gpu_info),
        stats,
    };
    Ok(serde_json::to_value(result).expect("a result serialises"))
}

/// `job.done`'s `media` object, as a look's (`diag::job_media`); `hw` is the decoder that
/// opened, never the first candidate's word (#133).
fn job_media(
    frames: &[PreviewFrame],
    decode: Option<(fin_media::VideoCodec, &'static str)>,
    hw: bool,
    rate: Option<fin_core::Rational>,
    render_micros: u64,
    stats: &LookStats,
) -> JobMedia {
    let largest = frames
        .iter()
        .max_by_key(|f| u64::from(f.width) * u64::from(f.height))
        .map(|f| (f.width, f.height));
    let n = u32::try_from(frames.len()).unwrap_or(u32::MAX);
    JobMedia {
        cache_hit: stats.sources_reused > 0 && stats.sources_opened == 0,
        ..diag::run_media(&RunFacts {
            decode,
            hw,
            largest,
            frames: n,
            rt_factor_milli: diag::rt_factor_milli(u64::from(n), rate, render_micros),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpremultiplies_with_rounding_and_clears_transparent_colour() {
        let mut px = [0, 0, 0, 0, 10, 20, 30, 0, 64, 32, 0, 128, 200, 100, 50, 255];
        unpremultiply(&mut px);
        assert_eq!(
            px,
            [0, 0, 0, 0, 0, 0, 0, 0, 128, 64, 0, 128, 200, 100, 50, 255]
        );
    }
}
