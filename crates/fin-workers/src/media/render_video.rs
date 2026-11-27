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
//! - **Frame blending** (6D Decision 26): a clip with `frameBlend: blend` draws the two frames
//!   around its source time through [`Sources::frame_pair`], the call `media.look`'s
//!   `Pictures` makes, kept inside the clip's source range by the same `frame_pair_at`. Both
//!   frames come from the original the clip already reads, so no input is added.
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

use fin_compositor::{
    FramePair, LayerIssue, Nv12Frame, Picture, PictureProvider, Skipped, letterbox,
};
use fin_core::eval::{ItemKind, Layer, eval_frame};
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
use super::sources::{Sources, micros_since};
use super::{Warm, job_error};

/// `PLAN_MISMATCH` with `reason` and `details` (internal: the host and the worker disagree).
fn plan_mismatch(reason: &str, message: String, mut details: Value) -> JobError {
    details["reason"] = json!(reason);
    JobError::new("PLAN_MISMATCH", message).with_details(details)
}

/// Refuses a render manifest that lists any proxy (module docs).
pub(super) fn check_manifest(m: &RenderManifest) -> Result<(), JobError> {
    let assets: Vec<&str> = m
        .assets
        .iter()
        .filter(|a| !a.proxies.is_empty())
        .map(|a| a.asset.as_str())
        .collect();
    if assets.is_empty() {
        return Ok(());
    }
    Err(plan_mismatch(
        "proxyInRender",
        format!(
            "the render manifest lists a proxy for {} (an export reads originals only)",
            assets.join(", ")
        ),
        json!({ "assets": assets }),
    ))
}

/// An export's pictures: clip frames from the originals-only [`Sources`], a blended clip's pair
/// (6D Decision 26) through [`Sources::frame_pair`] as a look's `Pictures` asks it; every other
/// kind answers as 6A's `SourceProvider` does (`LAYER_UNAVAILABLE {reason: notYet}`) until
/// Task 19 renders them through `Pictures`.
struct Clips<'s, 'a>(&'s mut Sources<'a>);

impl PictureProvider for Clips<'_, '_> {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        PictureProvider::picture(&mut *self.0, l)
    }

    fn frame_pair(&mut self, l: &Layer) -> Result<FramePair<'_>, LayerIssue> {
        if l.kind == ItemKind::Clip {
            return self.0.frame_pair(l);
        }
        self.picture(l).map(FramePair::single)
    }
}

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
        let mut src = Sources::render(self.manifest, &mut warm.sources, &warm.backends);
        let state = warm.gpu.as_mut().expect("made above");
        let started = Instant::now();
        let rendered = state
            .compositor
            .render(&state.gpu, &plan, &mut Clips(&mut src), picture);
        let readback = state.compositor.last_readback_micros();
        self.stats.opened += src.opened;
        self.stats.reused += src.reused;
        self.stats.proxied += src.proxied;
        self.stats.fallbacks += u32::try_from(src.fallbacks.len()).unwrap_or(u32::MAX);
        if self.stats.first_decode.is_none() {
            self.stats.first_decode = src.first_decode;
            self.stats.first_decode_hw = src.first_decode_hw;
        }
        let out_of_range = std::mem::take(&mut src.out_of_range);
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
        self.classify(n, t, &rendered.skipped, &out_of_range)?;
        let frame = letterbox::frame_nv12(&rendered.rgba8, picture, &self.viewport);
        if self.diagnostics {
            // Decode happens inside `render` (the compositor asks the sources for each layer).
            let decode: u64 = src.decodes.iter().map(|d| d.1).sum();
            let composite = micros_since(started)
                .saturating_sub(decode)
                .saturating_sub(readback);
            let api = warm.gpu.as_ref().expect("made above").gpu.info().backend;
            let book = &mut warm.render_stats;
            for &(backend, micros) in &src.decodes {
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

/// The failure for frame `n`'s refusing skips (`code` is the first's). Spec §17's shape at
/// the top: the first refusing skip's own details (`CODEC_UNAVAILABLE {asset, codec,
/// direction}`, `ORIGINALS_MISSING {asset, reason}`, …), then `at`, `frame`, `items` (every
/// refusing skip of the frame) and, for `ORIGINALS_MISSING`, `assets` (each once).
fn refusal(n: u64, t: Rational, code: &str, refusing: &[&Skipped]) -> JobError {
    let items: Vec<Value> = refusing
        .iter()
        .map(|s| json!({ "item": s.item, "kind": s.kind, "code": s.code, "details": s.details }))
        .collect();
    let mut details = match refusing.first().map(|s| &s.details) {
        Some(Value::Object(m)) => Value::Object(m.clone()),
        _ => json!({}),
    };
    details["at"] = json!(t);
    details["frame"] = json!(n);
    details["items"] = json!(items);
    if code == "ORIGINALS_MISSING" {
        let mut assets: Vec<Value> = Vec::new();
        for s in refusing.iter().filter(|s| s.code == code) {
            let a = json!({ "asset": s.details["asset"], "reason": s.details["reason"] });
            if !assets.contains(&a) {
                assets.push(a);
            }
        }
        details["assets"] = json!(assets);
    }
    let names: Vec<&str> = refusing.iter().map(|s| s.item.as_str()).collect();
    JobError::new(
        code,
        format!(
            "frame {n} at {t}: {} cannot be drawn ({code}); an export refuses what a look skips",
            names.join(", ")
        ),
    )
    .with_details(details)
}

/// The plan samples by frame index: exactly one at each of `range.sample_frames()` (module
/// docs). A sample at no frame of that set, or a second one on a frame, is
/// `PLAN_MISMATCH {reason: extraSample}`; a frame of the set without one, `noSample`.
fn sampled_frames<'s>(
    range: &RenderRange,
    samples: &'s [PlanSample],
) -> Result<BTreeMap<u64, &'s str>, JobError> {
    let want = range.sample_frames();
    let mut by_frame = BTreeMap::new();
    for s in samples {
        let at_frame = frame_index(range, s.at);
        let n = at_frame.filter(|n| want.binary_search(n).is_ok());
        let extra = |why: &str| {
            plan_mismatch(
                "extraSample",
                format!("the plan sample at {} {why}", s.at),
                json!({ "at": s.at, "frame": at_frame }),
            )
        };
        let Some(n) = n else {
            return Err(extra("is at no sampled frame (0, every 10 s, the last)"));
        };
        if by_frame.insert(n, s.blake3.as_str()).is_some() {
            return Err(extra("is the second for its frame"));
        }
    }
    for n in want {
        if !by_frame.contains_key(&n) {
            let at = range.frame_time(n).map_err(job_error)?;
            return Err(plan_mismatch(
                "noSample",
                format!("frame {n} at {at} has no plan sample"),
                json!({ "at": at, "frame": n }),
            ));
        }
    }
    Ok(by_frame)
}

/// The output frame at `t`: `(t − from) × rate` when it is a whole number below `N`.
fn frame_index(range: &RenderRange, t: Rational) -> Option<u64> {
    let x = t
        .checked_sub(range.from)
        .ok()?
        .checked_mul(range.rate)
        .ok()?;
    if x.den() != 1 || x.is_negative() {
        return None;
    }
    u64::try_from(x.num()).ok().filter(|&n| n < range.frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range_25s() -> RenderRange {
        let r = |n| Rational::from_int(n);
        RenderRange::of(r(0), r(25), r(30), r(25)).unwrap()
    }

    fn at_frames(range: &RenderRange, frames: &[u64]) -> Vec<PlanSample> {
        frames
            .iter()
            .map(|&n| PlanSample {
                at: range.frame_time(n).unwrap(),
                blake3: format!("{n:064}"),
            })
            .collect()
    }

    fn reason(e: &JobError) -> (&str, &Value) {
        assert_eq!(e.code, "PLAN_MISMATCH", "{e:?}");
        (e.details["reason"].as_str().unwrap(), &e.details["frame"])
    }

    fn skip(item: &str, code: &str, details: Value) -> Skipped {
        Skipped {
            item: item.into(),
            kind: fin_core::eval::ItemKind::Clip,
            code: code.into(),
            details,
            drawn: false,
        }
    }

    #[test]
    fn a_refusal_keeps_the_first_skips_details_at_the_top() {
        let t = Rational::new(1, 2).unwrap();
        let codec = skip(
            "c2",
            "CODEC_UNAVAILABLE",
            json!({ "asset": "a2", "codec": "h264", "direction": "decode" }),
        );
        let other = skip("c3", "LAYER_UNAVAILABLE", json!({ "reason": "notYet" }));
        let e = refusal(15, t, "CODEC_UNAVAILABLE", &[&codec, &other]);
        assert_eq!(e.code, "CODEC_UNAVAILABLE");
        let d = &e.details;
        assert_eq!(
            (&d["asset"], &d["codec"], &d["direction"]),
            (&json!("a2"), &json!("h264"), &json!("decode"))
        );
        assert_eq!((&d["at"], &d["frame"]), (&json!(t), &json!(15)));
        assert_eq!(
            d["items"][1],
            json!({ "item": "c3", "kind": "clip", "code": "LAYER_UNAVAILABLE", "details": { "reason": "notYet" } })
        );
        assert!(d.get("assets").is_none());
        // `ORIGINALS_MISSING`: the first's `{asset, reason}` on top, every asset listed once.
        let gone = |item, asset| {
            skip(
                item,
                "ORIGINALS_MISSING",
                json!({ "asset": asset, "reason": "missing" }),
            )
        };
        let (a, b, c) = (gone("c1", "a1"), gone("c2", "a1"), gone("c3", "a3"));
        let e = refusal(0, t, "ORIGINALS_MISSING", &[&a, &b, &c]);
        assert_eq!(
            (&e.details["asset"], &e.details["reason"]),
            (&json!("a1"), &json!("missing"))
        );
        assert_eq!(
            e.details["assets"],
            json!([{ "asset": "a1", "reason": "missing" }, { "asset": "a3", "reason": "missing" }])
        );
        // A skip whose details are not an object still gets the frame's facts.
        let odd = skip("c1", "LAYER_UNAVAILABLE", json!("text"));
        assert_eq!(
            refusal(3, t, "LAYER_UNAVAILABLE", &[&odd]).details["frame"],
            3
        );
    }

    #[test]
    fn samples_are_exactly_the_contract() {
        let g = range_25s();
        let good = at_frames(&g, &[0, 300, 600, 749]);
        let ok = sampled_frames(&g, &good).unwrap();
        assert_eq!(ok.keys().copied().collect::<Vec<_>>(), g.sample_frames());
        // In any order.
        let shuffled = at_frames(&g, &[749, 0, 600, 300]);
        assert!(sampled_frames(&g, &shuffled).is_ok());
        // A missing 10 s sample, a missing first or last.
        for (frames, missing) in [
            (&[0, 300, 749][..], 600),
            (&[300, 600, 749][..], 0),
            (&[0, 300, 600][..], 749),
        ] {
            let samples = at_frames(&g, frames);
            let e = sampled_frames(&g, &samples).unwrap_err();
            assert_eq!(reason(&e), ("noSample", &json!(missing)));
        }
        // Two samples on one frame, a sample on a frame outside the set, one off the grid.
        let twice = at_frames(&g, &[0, 0, 300, 600, 749]);
        let e = sampled_frames(&g, &twice).unwrap_err();
        assert_eq!(reason(&e), ("extraSample", &json!(0)));
        let extra = at_frames(&g, &[0, 1, 300, 600, 749]);
        let e = sampled_frames(&g, &extra).unwrap_err();
        assert_eq!(reason(&e), ("extraSample", &json!(1)));
        let mut off = at_frames(&g, &[0, 300, 600, 749]);
        off.push(PlanSample {
            at: Rational::new(1, 60).unwrap(),
            blake3: "0".repeat(64),
        });
        let e = sampled_frames(&g, &off).unwrap_err();
        assert_eq!(reason(&e), ("extraSample", &Value::Null));
        assert_eq!(e.details["at"], json!(Rational::new(1, 60).unwrap()));
    }
}
