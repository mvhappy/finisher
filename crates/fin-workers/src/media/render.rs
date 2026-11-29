//! `media.render` v1 (6E plan Task 12; Decisions 6, 8, 12–15, 18, 20; spec §9.1): an export or
//! a QA render of `[from, to)` of a timeline into the job's `out/<outName>`, cold.
//!
//! 1. **Inputs:** the params (`RenderParams::check`; the plan samples and the audio plan's hash
//!    `prepare` computed win from `start.job.extra`, as `media.look`'s do; `--replay` reads them
//!    from `in/params.json`), `in/snapshot.json` (the branch at the rev preflight checked) and
//!    `in/manifest.json` (originals only: a listed proxy is `PLAN_MISMATCH {reason:
//!    proxyInRender}` before anything is read), and the passing SVG and template checks the
//!    host listed (`in/svg-checks.json`, `in/template-checks.json`, Task 19).
//! 2. **The audio first** (`render_audio.rs`, Decision 12): the range's audio plan
//!    (`eval_audio`) against the host's hash (`PLAN_MISMATCH {reason: hash | noSample, what:
//!    audio}`), mixed twice from the decoded originals (`mix_sources::Mode::Render`), the
//!    loudness decided and verified, encoded into `out/audio.pkt`.
//! 3. **Then the video** (`render_video.rs`, `render_pipeline.rs`, `render_encode.rs`): every
//!    frame from the originals into the template's frame, encoded on a second thread under the
//!    export policy and muxed with the spilled audio into `out/<outName>`, `moov` first. The
//!    scratch file is removed once the MP4 is whole.
//! 4. **Verification** (`render_verify.rs`, Decision 15): structure, the first and last frames
//!    against those sent, the whole audio track metered; a structural mismatch fails
//!    `ENCODE_FAILED {reason: verify, what}`, a quality miss warns `EXPORT_QUALITY_LOW`.
//! 5. **The answer** is [`RenderResult`] with the export report of Decision 20. Its `file` is
//!    the job's own `{external: false, path: "out/<outName>"}`: `finisherd` commits the file
//!    (Decision 16) and answers the destination in its place (Task 13).
//! 6. **Diagnostics** (Task 16; `start.diagnostics` on, else nothing is measured or sent): the
//!    result's `media` is `job.done`'s object (`diag::render_media`: the first source decoded,
//!    the video encoder, the template's frame, `N`, the output's seconds over the whole job's),
//!    and every stage goes to `render.stats`: `decode`, `composite`, `readback` (the render
//!    thread), `encode` (the encode thread's book, added once it is joined), `decodeAudio`, `mix`
//!    and `encodeAudio`.
//!
//! **Failures leave nothing in `out/`**: any error (cancel included) removes the MP4 and the
//! scratch file. A write that fails (a full disk) is `ENCODE_FAILED {reason: io, what: audio |
//! video}`. Progress is `{phase: mixMeasure | mixEncode | video | verify, done, total}`. The job
//! reads only the originals and fonts the manifest names (no cache entry) and writes only `out/`.

use std::time::Instant;

use fin_codecs::RateControl;
use fin_core::eval::{AudioPlan, eval_audio};
use fin_core::{CoreError, Project};
use fin_jobs::worker::JobCtx;
use fin_jobs::{JobError, Progress, ProgressUnit, StartJob};
use fin_media::export::fit;
use fin_media::export::template::EncoderChoice;
use fin_media::jobs::render::{
    ExportFile, ExportReport, RenderResult, ReportDigests, ReportRange, ReportVideo,
};
use fin_media::jobs::{
    JobSnapshot, PlanSample, QualityWorst, RenderManifest, RenderParams, SVG_CHECKS_FILE,
    TEMPLATE_CHECKS_FILE, audio_plan_hash,
};
use fin_media::{AUDIO_VERSION, RENDER_VERSION, VideoCodec};
use fin_shm::JobDir;
use serde_json::{Value, json};

use super::diag::{self, RenderBook, RenderFacts};
use super::encode_pipeline::{Track, timing};
use super::inputs::{self, MANIFEST_CAP, SNAPSHOT_CAP};
use super::lottie_sizes::SizeAsk;
use super::mix_sources::{Mode, Opener};
use super::pictures::Checks;
use super::render_audio::{self, AudioCtl, AudioOut, AudioPhase, ExportAudio, export_audio};
use super::render_encode::{self, ExportMux, export_config};
use super::render_level;
use super::render_pipeline::{self, JobCtl, Rendered, VideoOut};
use super::render_verify::{self, Expected, Verified, VerifyCtl, VerifyUnit};
use super::render_video::RenderFrames;
use super::sources::micros_since;
use super::{Warm, job_error};

/// A job's cancel and progress for the audio phases (in samples), and the book its stage
/// timings go to (diagnostics on).
struct AudioJob<'c, 'a>(&'c mut JobCtx<'a>, Option<&'c mut RenderBook>);

impl AudioCtl for AudioJob<'_, '_> {
    fn cancelled(&mut self) -> bool {
        self.0.cancelled().is_some()
    }

    fn progress(&mut self, phase: AudioPhase, done: u64, total: u64) {
        self.0.progress(
            Progress::new(done as f64, ProgressUnit::Frames)
                .of(total as f64)
                .phase(phase.name()),
        );
    }

    fn stats(&mut self) -> Option<&mut RenderBook> {
        self.1.as_deref_mut()
    }
}

/// A job's cancel and progress while the file is verified (in samples decoded).
struct VerifyJob<'c, 'a>(&'c mut JobCtx<'a>);

impl VerifyCtl for VerifyJob<'_, '_> {
    fn cancelled(&mut self) -> bool {
        self.0.cancelled().is_some()
    }

    fn decoder_cancel(&self) -> Option<std::sync::Arc<std::sync::atomic::AtomicBool>> {
        Some(self.0.cancel_token().cancel_flag())
    }

    fn progress(&mut self, unit: VerifyUnit, done: u64, total: u64) {
        let unit = match unit {
            VerifyUnit::Bytes => ProgressUnit::Bytes,
            VerifyUnit::Samples => ProgressUnit::Frames,
        };
        self.0.progress(
            Progress::new(done as f64, unit)
                .of(total as f64)
                .phase("verify"),
        );
    }
}

fn params_invalid(field: &str, e: impl std::fmt::Display) -> JobError {
    JobError::new("JOB_PARAMS_INVALID", format!("{field}: {e}"))
        .with_details(json!({ "field": field }))
}

/// The params, with what `prepare` handed over in `extra` (module docs, step 1).
fn params(job: &StartJob) -> Result<RenderParams, JobError> {
    let mut p: RenderParams =
        serde_json::from_value(job.params.clone()).map_err(|e| params_invalid("params", e))?;
    p.check().map_err(job_error)?;
    if let Some(extra) = job.extra.as_ref() {
        if let Some(v) = extra.get("planSamples") {
            p.plan_samples = serde_json::from_value::<Vec<PlanSample>>(v.clone())
                .map_err(|e| params_invalid("extra.planSamples", e))?;
        }
        if let Some(v) = extra.get("qualified") {
            p.qualified = serde_json::from_value(v.clone())
                .map_err(|e| params_invalid("extra.qualified", e))?;
        }
        if let Some(v) = extra.get("software") {
            p.software = serde_json::from_value(v.clone())
                .map_err(|e| params_invalid("extra.software", e))?;
        }
        if let Some(v) = extra.get("audioPlan") {
            p.audio_plan = Some(
                serde_json::from_value(v.clone())
                    .map_err(|e| params_invalid("extra.audioPlan", e))?,
            );
        }
    }
    Ok(p)
}

/// A write to `out/` that failed (`IO_ERROR` from the scratch file or the muxer) as the
/// export's `ENCODE_FAILED {reason: io, what}`; a source's read error (it names its `asset`)
/// and every other code are kept.
fn written(code: &str, message: &str, details: &Value, what: &str) -> Option<CoreError> {
    if code != "IO_ERROR" || details.get("asset").is_some() {
        return None;
    }
    Some(
        CoreError::new(
            "ENCODE_FAILED",
            format!("the export's {what} could not be written: {message}"),
        )
        .with_details(json!({ "reason": "io", "what": what, "cause": details })),
    )
}

fn audio_io(e: CoreError) -> CoreError {
    written(&e.code, &e.message, &e.details, "audio").unwrap_or(e)
}

fn video_io(e: JobError) -> JobError {
    match written(&e.code, &e.message, &e.details, "video") {
        Some(c) => job_error(c),
        None => e,
    }
}

/// `--replay` never replaces an output (review B3): one already in `out/` is refused.
fn refuse_leftovers(dir: &JobDir, names: &[&str]) -> Result<(), JobError> {
    for name in names {
        let path = dir.output().join(name);
        let made =
            fin_shm::create_new_output(&path).map_err(|e| inputs::relative_refusal(dir, e))?;
        drop(made);
        let _ = std::fs::remove_file(&path);
    }
    Ok(())
}

/// The digest over the plans the host and the worker agreed on: BLAKE3 of the plan samples'
/// and the audio plan hash's canonical JSON.
fn plan_digest(p: &RenderParams) -> String {
    let v = json!({ "planSamples": p.plan_samples, "audioPlan": p.audio_plan });
    blake3::hash(v.to_string().as_bytes()).to_hex().to_string()
}

pub fn run(job: &StartJob, ctx: &mut JobCtx<'_>, warm: &mut Warm) -> Result<Value, JobError> {
    let started = Instant::now();
    let p = params(job)?;
    #[cfg(feature = "test-hooks")]
    let faults = super::test_faults::Faults::set(job.extra.as_ref())?;
    let dir = inputs::job_dir(ctx)?;
    let snapshot: JobSnapshot = inputs::read_json(ctx, &dir, "in/snapshot.json", SNAPSHOT_CAP)?;
    let manifest = super::bound::manifest_and_inputs(ctx, &dir, warm)?;
    inputs::out_dir(ctx, &dir)?;
    if warm.replay {
        refuse_leftovers(&dir, &[&p.out_name, render_audio::SCRATCH])?;
    }
    warm.fonts.set(&manifest.fonts, warm.sources.inputs());
    warm.sources.forget_failures();
    let out = render(&p, &snapshot, &manifest, &dir, ctx, warm);
    if out.is_err() {
        let _ = std::fs::remove_file(dir.output().join(&p.out_name));
        let _ = std::fs::remove_file(dir.output().join(render_audio::SCRATCH));
    }
    let (report, facts) = out?;
    let media = facts.map(|f| {
        diag::render_media(&RenderFacts {
            wall_micros: micros_since(started),
            ..f
        })
    });
    #[allow(unused_mut)]
    let mut value =
        serde_json::to_value(RenderResult { report, media }).expect("a result serialises");
    #[cfg(feature = "test-hooks")]
    if let Some(path) = &faults.escape_create {
        value["testEscape"] = json!(super::test_faults::escape(path));
    }
    Ok(value)
}

/// Steps 2–6 of the module docs: the report, and (diagnostics on) what `job.done`'s `media`
/// says of the export, its wall time still to fill.
fn render(
    p: &RenderParams,
    snapshot: &JobSnapshot,
    manifest: &RenderManifest,
    dir: &JobDir,
    ctx: &mut JobCtx<'_>,
    warm: &mut Warm,
) -> Result<(ExportReport, Option<RenderFacts>), JobError> {
    let project = &snapshot.project;
    let diagnostics = ctx.diagnostics();
    let mut frames = RenderFrames::new(p, &p.plan_samples, project, manifest)?;
    frames.diagnostics = diagnostics;
    // The passing SVG and template checks the host listed (Task 19, as a look's): none listed,
    // none drawn, so the export refuses. A template's size class they do not cover is asked of
    // the host (`media.templateSizeCheck`, answered by a direct check for a render); `--replay`
    // asks no host and draws with what the job directory lists.
    frames.checks = Checks {
        svgs: inputs::read_json_if_granted(ctx, dir, SVG_CHECKS_FILE, MANIFEST_CAP)?
            .unwrap_or_default(),
        templates: inputs::read_json_if_granted(ctx, dir, TEMPLATE_CHECKS_FILE, MANIFEST_CAP)?
            .unwrap_or_default(),
        sizes: if warm.replay {
            SizeAsk::default()
        } else {
            SizeAsk::host(ctx)
        },
    };
    let plan = audio_plan(p, project)?;
    // The GPU before anything is decoded or an encoder chosen (6E Batch J review, Windows dual
    // GPU): the audio's decoders and the encoders an export may open are the compositor's
    // adapter's. The plan refusals above need none.
    let allowed = export_backends(p, warm)?;
    let audio = mix(p, &plan, manifest, &frames, dir, ctx, warm)?;
    let path = dir.output().join(&p.out_name);
    let cfg = export_config(
        &p.template,
        frames.viewport.frame,
        frames.range.rate,
        p.purpose,
    )
    .map_err(job_error)?;
    let session = render_encode::open(&cfg, &allowed).map_err(job_error)?;
    // A session on hardware the host did not qualify fails the export (a software-held one
    // VideoToolbox still ran on hardware); every encode pass, a restart's too, is checked again.
    render_encode::vouch(
        session.entry(),
        render_encode::modes(&session),
        &p.qualified,
        cfg.codec,
    )
    .map_err(job_error)?;
    let (timescale, tick) = timing(frames.range.rate).map_err(job_error)?;
    let mux = ExportMux {
        path: path.clone(),
        track: Track {
            timescale,
            tick,
            colour: cfg.colour,
            table: None,
        },
        reserve: ExportMux::reserve_for(frames.frames, Some(&audio.packets)),
        audio: Some(&audio.packets),
        qualified: &p.qualified,
    };
    // The encode thread's timings, added to the worker's book whatever the outcome.
    let mut encode_book = RenderBook::default();
    let video: Result<VideoOut, JobError> = {
        let mut src = Rendered {
            frames: &mut frames,
            warm: &mut *warm,
        };
        let book = diagnostics.then_some(&mut encode_book);
        render_pipeline::run(&mut src, session, &cfg, &mux, &mut JobCtl(&mut *ctx, book))
    };
    warm.render_stats.merge(encode_book);
    let video = video.map_err(video_io)?;
    let AudioOut {
        packets,
        report: audio_report,
        mix_digest,
        warnings: audio_warnings,
        ..
    } = audio;
    packets.remove();
    let expected = Expected {
        video: p.template.video.codec,
        audio: p.template.audio.codec,
        encoder: &audio_report.encoder,
        frames: frames.frames,
        size: frames.viewport.frame,
        timescale,
        tick,
        samples: frames.range.samples,
        priming: audio_report.priming,
        first: &video.first,
        last: &video.last,
        loudness: audio_report.loudness.after.integrated,
    };
    let Verified {
        report: verified,
        warnings: verify_warnings,
        bytes,
        blake3,
    } = render_verify::verify(
        &path,
        dir,
        &expected,
        &warm.backends,
        &mut VerifyJob(&mut *ctx),
    )
    .map_err(job_error)?;
    let bps = match cfg.rc {
        RateControl::Vbr { bps } => bps,
        _ => fit::bitrate(&p.template, frames.viewport.frame, frames.range.rate),
    };
    let derived = (p.template.video.codec == VideoCodec::H264)
        .then(|| {
            fit::h264_level(
                frames.viewport.frame,
                frames.range.rate,
                bps,
                p.template.video.profile,
            )
            .ok()
        })
        .flatten();
    let e = &video.encoded;
    // The level the mux wrote (6E Task 35), with `LEVEL_RAISED` above the derived one.
    let (level, raised) = render_level::report_level(derived, e.level.as_ref());
    let mut warnings = frames.warnings();
    warnings.extend(audio_warnings);
    warnings.extend(verify_warnings);
    warnings.extend(raised);
    let facts = diagnostics.then(|| {
        let decode = frames.stats.first_decode;
        RenderFacts {
            decode,
            // The decoder that opened (a hardware one that failed to open gave way to the
            // next), never the first candidate's word.
            hw: frames.stats.first_decode_hw.unwrap_or(false),
            frame: (frames.viewport.frame.width, frames.viewport.frame.height),
            frames: e.frames,
            rate: frames.range.rate,
            wall_micros: 0,
            encoder: diag::job_encoder(p.template.video.codec, e.entry.name, e.hw),
        }
    });
    let report = ExportReport {
        file: ExportFile::inside(format!("out/{}", p.out_name)),
        bytes,
        blake3,
        duration: frames.range.duration().map_err(job_error)?,
        frames: video.encoded.frames,
        rate: frames.range.rate,
        size: frames.viewport.frame,
        range: ReportRange {
            from: p.from,
            to: p.to,
        },
        template: p.template_ref(),
        purpose: p.purpose,
        video: ReportVideo {
            codec: p.template.video.codec,
            profile: p.template.video.profile,
            level,
            encoder: e.entry.name.to_string(),
            class: e.entry.class,
            hw: e.hw,
            bitrate: bps,
            qualified: (p.qualified.iter())
                .find(|q| e.hw && q.backend == e.entry.name)
                .map(|q| QualityWorst {
                    psnr: q.psnr,
                    ssim: q.ssim,
                }),
        },
        audio: audio_report,
        av_offset_samples: frames.range.av_offset_samples(),
        fell_back: e.fell_back.clone(),
        verify: verified,
        digests: ReportDigests {
            plan: plan_digest(p),
            render: frames.digest(),
            mix: mix_digest,
        },
        warnings,
        render_version: RENDER_VERSION,
        audio_version: AUDIO_VERSION,
        text_engine: None,
        plan_samples: p.plan_samples.clone(),
        rev: snapshot.rev,
        branch: p.branch.clone(),
    };
    Ok((report, facts))
}

/// The backends an export may encode with: the worker's GPU opened first (`look::gpu`, so the
/// job's backends are bound to the compositor's adapter, and on Windows remade on it), then
/// narrowed by [`render_encode::qualified_only_in`]. The encoder and every decoder open from what
/// the capability report kept (`extra.avoid`, `warm.backends`), never from the whole machine
/// (`warm.probe`); OD4 (Task 31): only the hardware encoders the host listed as qualified, with
/// this worker's check, and none for a `software` template.
pub(crate) fn export_backends(
    p: &RenderParams,
    warm: &mut Warm,
) -> Result<fin_codecs::ProbeResult, JobError> {
    super::look::gpu(warm)?;
    export_encoders(p, &warm.backends, &fin_codecs::quality_env).map_err(job_error)
}

/// `backends` narrowed to what the plan `p` lets an export open ([`export_backends`] once the
/// GPU is bound), the environment read by `env` (`fin_codecs::quality_env`): unqualified
/// hardware never (#544).
pub(crate) fn export_encoders(
    p: &RenderParams,
    backends: &fin_codecs::ProbeResult,
    env: &dyn Fn(Option<fin_codecs::AdapterBinding>) -> Option<String>,
) -> Result<fin_codecs::ProbeResult, CoreError> {
    render_encode::qualified_only_in(
        backends,
        p.template.video.codec,
        &p.qualified,
        p.software.as_deref(),
        p.template.video.encoder == EncoderChoice::Software,
        env,
    )
}

/// Step 2: the audio plan checked against the host's.
fn audio_plan(p: &RenderParams, project: &Project) -> Result<AudioPlan, JobError> {
    let plan = eval_audio(project, &p.timeline, p.from, p.to).map_err(job_error)?;
    let got = audio_plan_hash(&plan);
    if p.audio_plan.as_deref() != Some(got.as_str()) {
        let reason = if p.audio_plan.is_some() {
            "hash"
        } else {
            "noSample"
        };
        return Err(JobError::new(
            "PLAN_MISMATCH",
            format!(
                "the worker's audio plan of {} to {} differs from the host's ({reason})",
                p.from, p.to
            ),
        )
        .with_details(json!({
            "reason": reason,
            "what": "audio",
            "want": p.audio_plan,
            "got": got,
        })));
    }
    Ok(plan)
}

/// Step 2, then: the checked plan mixed and encoded.
fn mix(
    p: &RenderParams,
    plan: &AudioPlan,
    manifest: &RenderManifest,
    frames: &RenderFrames<'_>,
    dir: &JobDir,
    ctx: &mut JobCtx<'_>,
    warm: &mut Warm,
) -> Result<AudioOut, JobError> {
    let diagnostics = ctx.diagnostics();
    let inputs = warm.sources.inputs().clone();
    let mut sources = Opener::new(manifest, &inputs, Mode::Render);
    let a = ExportAudio {
        plan,
        range: &frames.range,
        template: &p.template,
        purpose: p.purpose,
    };
    let book = diagnostics.then_some(&mut warm.render_stats);
    export_audio(&a, &mut sources, dir, &mut AudioJob(ctx, book))
        .map_err(|e| job_error(audio_io(e)))
}

#[cfg(test)]
#[path = "render_fail_closed_test.rs"]
mod fail_closed_test;
