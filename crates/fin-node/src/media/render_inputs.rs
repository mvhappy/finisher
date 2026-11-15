//! The inputs of a `media.render` job (plan 6E Task 7b, Decisions 8, 9 and 10): the kind's
//! `prepare` over the project **at the rev preflight checked**. Nothing here touches napi, so
//! `tests/render_prepare.rs` includes this module natively; `render.rs` is the napi call.
//!
//! [`prepare`], given the project at `params.rev` ([`facts::read`], `REV_UNAVAILABLE` when the
//! store cannot reconstruct it) and the job's [`RenderParams`]:
//! 1. reads the facts again there ([`facts::facts`], the function `renderFacts` answers with),
//!    and refuses with the code of what they show ([`refusal`]: an original that is not there,
//!    moved or unreadable is `ORIGINALS_MISSING`, a fingerprint that moved `ASSET_CHANGED`, a
//!    caption block that does not measure `CAPTIONS_UNMEASURED`); facts whose digest is not
//!    `params.factsDigest` with no refusal of their own are `PLAN_MISMATCH {reason: hash}` (the
//!    digest does not say which fact moved);
//! 2. builds the manifest from the range's references (`inputs::build_manifest_for`: every
//!    asset the range reaches, not what sampled plans show) with **no proxy**, whatever the
//!    cache holds: an export never reads one (owner answer 4) and never sets A4's look-only
//!    substitution opt-in;
//! 3. samples the plans at frames `0`, `N − 1` and the frame at every 10 s of output
//!    ([`sample_frames`]): exactly on the frame grid, `from + n / rate`, so the worker's rule
//!    (exactly these frames, the first and last among them, none off the grid) holds; and hashes
//!    the audio plan of the whole range (`audio_plan_hash`);
//! 4. only then writes `snapshot.json` (the project at the rev), `manifest.json` and
//!    `params.json` (the params with `planSamples` and `audioPlan` filled) into the job's `in/`:
//!    a refused prepare writes nothing.

use std::collections::BTreeSet;
use std::path::Path;

use fin_core::eval::{eval_audio, eval_frame};
use fin_core::layout::TextMeasurer;
use fin_core::{CoreError, Project, Rational};
use fin_media::export::facts::{OriginalState, RenderFacts};
use fin_media::jobs::{PlanSample, RenderParams, RenderRange, audio_plan_hash};
use serde::Serialize;
use serde_json::json;

use super::facts::{self, Read};
use super::inputs;

/// Output seconds between plan samples (spec §3.3).
pub const SAMPLE_EVERY_SECS: i64 = 10;

/// What `prepareRenderJob` resolves to.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prepared {
    /// The rev of the snapshot written: the rev preflight checked.
    pub rev: u64,
    pub plan_samples: Vec<PlanSample>,
    /// The audio plan's hash over the range.
    pub audio_plan: String,
    /// The files the worker opens (the originals and the font files the manifest names), for
    /// its read grants: never a cache path.
    pub sources: Vec<String>,
}

/// `snapshot.json` as `fin_media::jobs::JobSnapshot` reads it, over a borrowed project.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot<'a> {
    branch: &'a str,
    rev: u64,
    project: &'a Project,
}

fn params_invalid(field: &str, message: String) -> CoreError {
    CoreError::new("JOB_PARAMS_INVALID", message).with_details(json!({ "field": field }))
}

/// The frames whose plans are sampled in a range of `frames` frames at `rate`: `0`, then
/// `⌊k · 10 · rate⌋` for `k = 1, 2, …` while it is below the last frame (every
/// [`SAMPLE_EVERY_SECS`] of output, exact; below 0.1 fps two `k` share a frame, listed once),
/// then the last, `N − 1`; ascending. The worker (Task 10, `RenderRange::sample_frames` on
/// `sp6e-t10`) requires exactly these frames: the two must stay one rule. `INVALID_RANGE` for
/// no frames.
pub fn sample_frames(frames: u64, rate: Rational) -> Result<Vec<u64>, CoreError> {
    let Some(last) = frames.checked_sub(1) else {
        return Err(CoreError::new("INVALID_RANGE", "the range has no frame")
            .with_details(json!({ "reason": "empty" })));
    };
    fin_core::frame_duration(rate)?;
    let (num, den) = (i128::from(rate.num()), i128::from(rate.den()));
    let every = i128::from(SAMPLE_EVERY_SECS);
    let mut out = vec![0];
    for k in 1i128.. {
        match u64::try_from((every * k * num).div_euclid(den)) {
            Ok(n) if n < last => {
                if n > out[out.len() - 1] {
                    out.push(n);
                }
            }
            _ => break,
        }
    }
    if last > 0 {
        out.push(last);
    }
    Ok(out)
}

/// 6A's reason for an original in `state` (`ORIGINALS_MISSING {assets: [{asset, reason}]}`).
fn reason(state: OriginalState) -> Option<&'static str> {
    Some(match state {
        OriginalState::Ok => return None,
        OriginalState::Missing => "missing",
        OriginalState::Link => "link",
        OriginalState::CloudOnly => "cloudOnly",
        OriginalState::Escapes => "escapes",
        OriginalState::Changed => "changed",
        OriginalState::Io => "io",
    })
}

fn originals_missing(assets: Vec<serde_json::Value>) -> CoreError {
    let n = assets.len();
    CoreError::new(
        "ORIGINALS_MISSING",
        format!("{n} original(s) the export needs cannot be read"),
    )
    .with_details(json!({ "assets": assets }))
    .with_fix(
        "put the originals back where the project expects them (a proxy never stands in for \
         an original in an export), then run `fin render` again",
    )
}

/// The refusal the facts show, in the preflight's order (originals, changed, captions), each
/// listing every asset or item it concerns; `None` when they show none.
pub fn refusal(f: &RenderFacts) -> Option<CoreError> {
    let missing: Vec<_> = f
        .originals
        .iter()
        .filter_map(|o| reason(o.state).map(|r| json!({ "asset": o.asset, "reason": r })))
        .collect();
    if !missing.is_empty() {
        return Some(originals_missing(missing));
    }
    let changed: Vec<&str> = f
        .originals
        .iter()
        .filter(|o| o.fingerprint_matches == Some(false))
        .map(|o| o.asset.as_str())
        .collect();
    if let Some(first) = changed.first() {
        return Some(
            CoreError::new(
                "ASSET_CHANGED",
                format!("the original of asset {first} changed since it was added"),
            )
            .with_details(json!({ "asset": first, "assets": changed }))
            .with_fix("relink or re-add the changed assets, then run `fin render` again"),
        );
    }
    if !f.refs.unmeasured.is_empty() {
        let items: Vec<&str> = f.refs.unmeasured.iter().map(|u| u.item.as_str()).collect();
        let keys: BTreeSet<&str> = f
            .refs
            .unmeasured
            .iter()
            .flat_map(|u| u.keys.iter().map(String::as_str))
            .collect();
        return Some(
            CoreError::new(
                "CAPTIONS_UNMEASURED",
                format!(
                    "{} caption block(s) in the range cannot be measured",
                    items.len()
                ),
            )
            .with_details(json!({ "items": items, "keys": keys }))
            .with_fix("install or pin the fonts the captions use, then run `fin render` again"),
        );
    }
    None
}

/// `params`' timeline and range are the ones the kind asked for (`prepareRenderJob`'s
/// arguments): `JOB_PARAMS_INVALID {field}` otherwise.
pub fn agrees(
    params: &RenderParams,
    timeline: &str,
    from: Rational,
    to: Rational,
) -> Result<(), CoreError> {
    for (field, ok) in [
        ("timeline", params.timeline == timeline),
        ("from", params.from == from),
        ("to", params.to == to),
    ] {
        if !ok {
            return Err(params_invalid(
                field,
                format!("params.{field} is not the {field} the job was prepared for"),
            ));
        }
    }
    Ok(())
}

/// The job's inputs for `params` over `r` (the project at `params.rev`), written into
/// `input_dir` (the job's `in/`, which must exist); see the module doc. `font_cache` is the
/// server's font cache root, named in the manifest; `m` the server's measurer.
pub fn prepare(
    r: &Read,
    params: &RenderParams,
    input_dir: &Path,
    font_cache: Option<&Path>,
    m: Option<&dyn TextMeasurer>,
) -> Result<Prepared, CoreError> {
    params.check()?;
    if params.branch != r.branch || params.rev != r.rev {
        return Err(params_invalid(
            "rev",
            format!(
                "params name rev {} of {}, the snapshot is rev {} of {}",
                params.rev, params.branch, r.rev, r.branch
            ),
        ));
    }
    let (timeline, from, to) = (params.timeline.as_str(), params.from, params.to);
    let f = facts::facts(r, timeline, Some(from), Some(to), m)?;
    if let Some(e) = refusal(&f) {
        return Err(e);
    }
    let digest = f.digest();
    if digest != params.facts_digest {
        return Err(CoreError::new(
            "PLAN_MISMATCH",
            format!(
                "the export's facts at rev {} moved since its preflight",
                r.rev
            ),
        )
        .with_details(json!({
            "reason": "hash",
            "what": "factsDigest",
            "expected": params.facts_digest,
            "actual": digest,
        }))
        .with_fix("run `fin render` again"));
    }
    let range = RenderRange {
        from: f.range.from,
        to: f.range.to,
        rate: f.range.rate,
        frames: f.range.frames,
        first_sample: f.range.first_sample,
        samples: f.range.samples,
    };
    let plan_samples = sample_frames(range.frames, range.rate)?
        .into_iter()
        .map(|n| {
            let at = range.frame_time(n)?;
            let plan = eval_frame(&r.project, timeline, at, m)?;
            Ok(PlanSample {
                at,
                blake3: inputs::plan_hash(&plan),
            })
        })
        .collect::<Result<Vec<_>, CoreError>>()?;
    let audio_plan = audio_plan_hash(&eval_audio(&r.project, timeline, from, to)?);
    let manifest = inputs::build_manifest_for(
        &r.project,
        &r.project_dir,
        &f.refs.assets,
        &f.refs.fonts,
        font_cache,
    );
    // An original that went between its facts and the manifest's stat fails here, not in the
    // worker.
    let gone: Vec<_> = manifest
        .assets
        .iter()
        .filter(|a| a.original.is_none())
        .map(|a| json!({ "asset": a.asset, "reason": "missing" }))
        .collect();
    if !gone.is_empty() {
        return Err(originals_missing(gone));
    }
    let mut out = params.clone();
    out.plan_samples = plan_samples.clone();
    out.audio_plan = Some(audio_plan.clone());
    let snapshot = Snapshot {
        branch: &r.branch,
        rev: r.rev,
        project: &r.project,
    };
    inputs::write_json(input_dir, "snapshot.json", &snapshot)?;
    inputs::write_json(input_dir, "manifest.json", &manifest)?;
    inputs::write_json(input_dir, "params.json", &out)?;
    Ok(Prepared {
        rev: r.rev,
        plan_samples,
        audio_plan,
        sources: inputs::source_files(&manifest),
    })
}
