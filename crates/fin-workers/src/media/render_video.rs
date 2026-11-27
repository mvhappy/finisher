//! An export's video frames (6E plan Task 10; Decisions 6, 7, 8, 10, 11, 14): for output frame
//! `n` of a `media.render` range, the plan at `from + n / rate` (`eval_frame` over the
//! snapshot, with the worker's measurer), its BLAKE3 against the plan sample at the frames the
//! host sampled, a GPU render **from the originals only** (`Sources::render`,
//! [`SourceMode::Render`](super::sources::SourceMode)) at the fitted picture size, every skip
//! classed by `export::severity` (the first refusing one fails the job; a warning is kept for
//! the report), the CPU NV12 conversion and the letterbox pad into the template's frame, and
//! the `renderDigest` (BLAKE3 over each frame's Y then UV plane, in frame order).
//!
//! - **No proxy ever reaches an export** (owner answer 4): [`check_manifest`] refuses a render
//!   manifest that lists one (`PLAN_MISMATCH {reason: proxyInRender}`), and the provider reads
//!   originals whatever it is told. A missing, changed or unlisted original fails the job
//!   `ORIGINALS_MISSING` with the opener's reason (Decision 10; `notInManifest` is a bug in
//!   `eval::range::references`, never a skip).
//! - **Plan samples** (Decision 8): exactly one at each frame of
//!   `RenderRange::sample_frames` (0, every 10 s of output, `N − 1`; the host's `prepare` uses
//!   the same function): a missing one is `PLAN_MISMATCH {reason: noSample}`, a sample on any
//!   other time or a second on one frame `{reason: extraSample}`; a sampled frame whose plan
//!   hashes differently is `{reason: hash}`.
//! - **Every layer kind** (Task 19): the frame is drawn through 6D's `Pictures`, the provider a
//!   look uses, over the originals-only `Sources`: clips (a blended clip's pair too, 6D
//!   Decision 26, kept inside the clip's source range by `frame_pair_at`), images, SVGs (only
//!   with a passing `media.svgCheck` of their bytes, `in/svg-checks.json`), Lottie templates
//!   (thorvg in this worker, only with a passing `media.templateCheck` of the same bytes,
//!   `in/template-checks.json`, at a size class its verdicts cover; a class they neither pass
//!   nor refuse is asked of the host, which checks it directly and waits, `lottie_sizes.rs`),
//!   captions, mattes (legacy masks and mask list entries), LUTs, nested groups and adjustment
//!   layers. What a look draws anyway and reports (a missing matte drawn unmasked) an export
//!   refuses: every skip goes through `export::severity`. A caption whose glyphs are not the
//!   plan's fails the job (`PLAN_MISMATCH {reason: glyphs}`), as it fails a look.
//! - **The frame fit** (Decision 7): the plan is rendered by the unchanged
//!   `Compositor::render` at the viewport's size and placed in the template's frame by
//!   `letterbox::frame_nv12` (padded in RGBA, then converted: the T5 oracle's own frame
//!   function); bars add the warning `EXPORT_ASPECT_FIT`.
//!
//! Nothing here writes a file or checks cancel: the pipeline (Task 11) calls [`render`]
//! between its own cancel checks and hands each frame to the encoder.
//!
//! **Diagnostics** (Task 16, [`RenderFrames::diagnostics`]): each frame's source decodes go to
//! `render.stats` as `decode` rows (by decoder), the readback (the map and copy out, once the
//! GPU has finished the frame) as `readback` and the rest of the frame (recording, submitting
//! and the GPU's execution of the composite, the CPU NV12 conversion and the pad) as
//! `composite` (by GPU API).
//!
//! [`render`]: RenderFrames::render

use std::collections::BTreeMap;
use std::time::Instant;

use fin_compositor::{Nv12Frame, Skipped, letterbox};
use fin_core::eval::eval_frame;
use fin_core::events::payloads::RenderPhase;
use fin_core::view::timeline_end;
use fin_core::{CoreError, Project, Rational};
use fin_jobs::JobError;
use fin_media::Size;
use fin_media::VideoCodec;
use fin_media::export::fit::{self, Viewport};
use fin_media::export::severity::{self, Severity};
use fin_media::jobs::{PlanSample, RenderManifest, RenderParams, RenderRange};
use serde_json::{Value, json};

use super::look::{gpu, plan_hash};
use super::pictures::{Checks, Pictures};
use super::render_video_checks::check_manifest;
use super::render_video_checks::{plan_mismatch, refusal, sampled_frames};
use super::sources::{Sources, micros_since};
use super::{Warm, job_error};

/// What the frames' sources did, over the whole range.
#[derive(Debug, Default, Clone)]
pub(super) struct FrameStats {
    pub opened: u32,
    pub reused: u32,
    /// Layers drawn from a proxy: always 0 (the provider reads originals only).
    pub proxied: u32,
    /// Proxies the provider tried and passed over: always 0 (it never tries one).
    pub fallbacks: u32,
    /// The first source decoded: its codec and the decoder's backend.
    pub first_decode: Option<(VideoCodec, &'static str)>,
    /// Whether the decoder that decoded it runs on hardware (`job.done.media.hw`).
    pub first_decode_hw: Option<bool>,
}

/// The frames of one `media.render` range (module docs).
pub(super) struct RenderFrames<'a> {
    project: &'a Project,
    manifest: &'a RenderManifest,
    timeline: &'a str,
    pub range: RenderRange,
    /// `N`.
    pub frames: u64,
    /// The picture's place in the template's frame.
    pub viewport: Viewport,
    /// The plan sample's hash by frame index.
    samples: BTreeMap<u64, &'a str>,
    digest: blake3::Hasher,
    fit_warning: Option<CoreError>,
    /// One warning per (code, item), in the order met.
    warned: Vec<CoreError>,
    pub stats: FrameStats,
    /// Stage timings go to `warm.render_stats` (`start.diagnostics` on; module docs).
    pub diagnostics: bool,
    /// The passing SVG and template checks the job's pictures draw with, and its size
    /// questions to the host (none: no SVG or template is drawn, so each refuses).
    pub checks: Checks,
}

impl<'a> RenderFrames<'a> {
    /// The frames of `params`' range over `project`, after [`check_manifest`].
    pub fn new(
        params: &'a RenderParams,
        samples: &'a [PlanSample],
        project: &'a Project,
        manifest: &'a RenderManifest,
    ) -> Result<Self, JobError> {
        check_manifest(manifest)?;
        Self::build(params, samples, project, manifest)
    }

    /// [`new`](Self::new) without the manifest check, for the `test-hooks` probe alone: the
    /// provider still reads originals only, and the probe tests that guard on its own.
    #[cfg(feature = "test-hooks")]
    pub fn without_manifest_check(
        params: &'a RenderParams,
        samples: &'a [PlanSample],
        project: &'a Project,
        manifest: &'a RenderManifest,
    ) -> Result<Self, JobError> {
        Self::build(params, samples, project, manifest)
    }

    fn build(
        params: &'a RenderParams,
        samples: &'a [PlanSample],
        project: &'a Project,
        manifest: &'a RenderManifest,
    ) -> Result<Self, JobError> {
        let tl = project
            .timelines
            .iter()
            .find(|t| t.id == params.timeline)
            .ok_or_else(|| {
                JobError::new(
                    "NOT_FOUND",
                    format!("timeline {} does not exist", params.timeline),
                )
                .with_details(json!({ "id": params.timeline, "kind": "timeline" }))
            })?;
        let end = timeline_end(tl).map_err(job_error)?;
        let range = RenderRange::of(params.from, params.to, tl.rate, end).map_err(job_error)?;
        let timeline = Size::new(tl.resolution.width, tl.resolution.height);
        let frame = fit::output_size(&params.template, timeline).map_err(job_error)?;
        let viewport = fit::fit_inside(timeline, frame);
        let fit_warning = fit::aspect_fit_warning(timeline, &viewport, &params.template.name);
        Ok(RenderFrames {
            project,
            manifest,
            timeline: &params.timeline,
            samples: sampled_frames(&range, samples)?,
            frames: range.frames,
            range,
            viewport,
            digest: blake3::Hasher::new(),
            fit_warning,
            warned: Vec::new(),
            stats: FrameStats::default(),
            diagnostics: false,
            checks: Checks::default(),
        })
    }

    /// Starts over at frame 0 (an encoder `Restart`, Task 11): the digest and the skip
    /// warnings are the next pass's.
    pub fn restart(&mut self) {
        self.digest = blake3::Hasher::new();
        self.warned.clear();
    }

    /// The `renderDigest` of the frames rendered since the start (or the last restart).
    pub fn digest(&self) -> String {
        self.digest.clone().finalize().to_hex().to_string()
    }

    /// `EXPORT_ASPECT_FIT` (when the frame has bars), then each warning skip once.
    pub fn warnings(&self) -> Vec<CoreError> {
        self.fit_warning
            .iter()
            .chain(&self.warned)
            .cloned()
            .collect()
    }

    /// Output frame `n` (`n < N`), in the template's frame.
    pub fn render(&mut self, n: u64, warm: &mut Warm) -> Result<Nv12Frame, JobError> {
        let t = self.range.frame_time(n).map_err(job_error)?;
        let plan = eval_frame(self.project, self.timeline, t, Some(warm.fonts.measurer()))
            .map_err(job_error)?;
        if let Some(&want) = self.samples.get(&n) {
            let got = plan_hash(&plan);
            if got != want {
                return Err(plan_mismatch(
                    "hash",
                    format!("the worker's plan of frame {n} at {t} differs from the host's"),
                    json!({ "at": t, "frame": n, "want": want, "got": got }),
                ));
            }
        }
        gpu(warm)?;
        let picture = self.viewport.picture();
        // What the capability report kept (`extra.avoid`), as every media job opens from.
        let src = Sources::render(self.manifest, &mut warm.sources, &warm.backends);
        let mut pics = Pictures::new(
            src,
            &warm.fonts,
            self.project,
            &mut warm.pictures,
            &self.checks,
            picture,
            plan.resolution,
        );
        let state = warm.gpu.as_mut().expect("made above");
        let started = Instant::now();
        let rendered = state
            .compositor
            .render(&state.gpu, &plan, &mut pics, picture);
        let readback = state.compositor.last_readback_micros();
        // A caption whose glyphs are not the plan's fails the export, as it fails a look.
        if let Some(mut e) = pics.take_fatal() {
            e.details["at"] = json!(t);
            e.details["frame"] = json!(n);
            return Err(job_error(e));
        }
        let src = &mut pics.sources;
        self.stats.opened += src.opened;
        self.stats.reused += src.reused;
        self.stats.proxied += src.proxied;
        self.stats.fallbacks += u32::try_from(src.fallbacks.len()).unwrap_or(u32::MAX);
        if self.stats.first_decode.is_none() {
            self.stats.first_decode = src.first_decode;
            self.stats.first_decode_hw = src.first_decode_hw;
        }
        let out_of_range = std::mem::take(&mut src.out_of_range);
        let decodes = std::mem::take(&mut src.decodes);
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
        self.classify(n, t, &rendered.skipped, &out_of_range)?;
        let frame = letterbox::frame_nv12(&rendered.rgba8, picture, &self.viewport);
        if self.diagnostics {
            // Decode happens inside `render` (the compositor asks the sources for each layer).
            let decode: u64 = decodes.iter().map(|d| d.1).sum();
            let composite = micros_since(started)
                .saturating_sub(decode)
                .saturating_sub(readback);
            let api = warm.gpu.as_ref().expect("made above").gpu.info().backend;
            let book = &mut warm.render_stats;
            for &(backend, micros) in &decodes {
                book.record(RenderPhase::Decode, backend, micros);
            }
            book.record(RenderPhase::Composite, &api, composite);
            book.record(RenderPhase::Readback, &api, readback);
        }
        self.digest.update(&frame.y);
        self.digest.update(&frame.uv);
        Ok(frame)
    }

    /// Every skip through `export::severity` (Decision 11): a refusing skip fails the job with
    /// the first one's code and every refusing item of the frame; a warning is kept once per
    /// (code, item). A source time out of its original's range (spec §10.2) is the warning
    /// `SOURCE_OUT_OF_RANGE`.
    fn classify(
        &mut self,
        n: u64,
        t: Rational,
        skipped: &[Skipped],
        out_of_range: &[(String, Rational)],
    ) -> Result<(), JobError> {
        let refusing: Vec<&Skipped> = skipped
            .iter()
            .filter(|s| severity::of(&s.code) == Severity::Refuse)
            .collect();
        if let Some(first) = refusing.first() {
            return Err(refusal(n, t, &first.code, &refusing));
        }
        let mut found: Vec<(&str, &str, Value)> = skipped
            .iter()
            .map(|s| (s.code.as_str(), s.item.as_str(), s.details.clone()))
            .collect();
        found.extend(out_of_range.iter().map(|(item, time)| {
            (
                "SOURCE_OUT_OF_RANGE",
                item.as_str(),
                json!({ "time": time }),
            )
        }));
        for (code, item, details) in found {
            let seen = self
                .warned
                .iter()
                .any(|w| w.code == code && w.details["item"] == item);
            if seen {
                continue;
            }
            let mut d = match details {
                Value::Object(m) => Value::Object(m),
                _ => json!({}),
            };
            d["item"] = json!(item);
            d["at"] = json!(t);
            // `CoreError::new` takes a static code; a skip's code is the provider's string.
            let mut w = CoreError::new(
                "SOURCE_OUT_OF_RANGE",
                format!("{item} at {t}: {code} (drawn; the export goes on)"),
            )
            .with_details(d);
            w.code = code.to_owned();
            self.warned.push(w);
        }
        Ok(())
    }
}

