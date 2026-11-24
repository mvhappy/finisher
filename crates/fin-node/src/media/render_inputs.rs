//! The inputs of a `media.render` job (plan 6E Task 7b, Decisions 8, 9 and 10): the kind's
//! `prepare` over the project **at the rev preflight checked**. Nothing here touches napi, so
//! `tests/render_prepare.rs` includes this module natively; `render.rs` is the napi call.
//!
//! [`prepare`], given the project at `params.rev` ([`facts::read`], `REV_UNAVAILABLE` when the
//! store cannot reconstruct it) and the job's [`RenderParams`]:
//! 1. reads the facts again there ([`facts::facts`], the function `renderFacts` answers with)
//!    and runs the preflight over them (`export::preflight::check`, [`preflight_refusal`]):
//!    the first refusal fails the job with its own code (`EXPORT_TEMPLATE_UNSUPPORTED`,
//!    `ORIGINALS_MISSING`, `ASSET_CHANGED`, `CODEC_UNAVAILABLE`, `CAPTIONS_UNMEASURED`, …);
//!    facts whose digest is not `params.factsDigest` with no refusal of their own are
//!    `PLAN_MISMATCH {reason: hash}` (the digest does not say which fact moved);
//! 2. builds the manifest from the range's references (`inputs::build_manifest_for`: every
//!    asset the range reaches, not what sampled plans show) with **no proxy**, whatever the
//!    cache holds: an export never reads one (owner answer 4) and never sets A4's look-only
//!    substitution opt-in;
//! 3. samples the plans at exactly `RenderRange::sample_frames` (frame `0`, every 10 s of
//!    output, `N − 1`: the one definition, which the worker requires), each at
//!    `frame_time(n) = from + n / rate`, so every sample is on the frame grid; and hashes the
//!    audio plan of the whole range (`audio_plan_hash`);
//! 4. only then writes `snapshot.json` (the project at the rev, `legacy` paths blanked),
//!    `manifest.json`, `inputs.json` and `params.json` (the params with `planSamples` and
//!    `audioPlan` filled) into the job's `in/`: a refused prepare writes nothing. An original
//!    that is not here (`materialise::original_here` under the request's roots) fails it
//!    `ORIGINALS_MISSING` first; the kind's materialiser binds the inputs after (#327).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use fin_core::eval::{eval_audio, eval_frame};
use fin_core::layout::TextMeasurer;
use fin_core::{CoreError, Rational};
use fin_media::Size;
use fin_media::export::facts::RenderFacts;
use fin_media::export::fit;
use fin_media::export::preflight::{self, DestinationFact, PreflightFacts};
use fin_media::jobs::{
    ExportFile, JobSnapshot, MediaCapabilities, PlanSample, QualifiedEncoder, RenderParams,
    RenderRange, audio_plan_hash,
};
use serde::Serialize;
use serde_json::json;

use super::facts::{self, Read};
use super::inputs;

/// What `prepareRenderJob` resolves to.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prepared {
    /// The rev of the snapshot written: the rev preflight checked.
    pub rev: u64,
    pub plan_samples: Vec<PlanSample>,
    /// The audio plan's hash over the range.
    pub audio_plan: String,
    /// The stored strings of the `legacy` assets, by asset id, for the materialiser (which
    /// binds the inputs and answers the read grants: never a cache path).
    pub legacy: BTreeMap<String, String>,
    /// The largest file the export may be (Decision 16, `export::preflight::size_cap` over the
    /// template's bitrate at the output size, the range's frames and rate): the commit's cap.
    pub size_cap: u64,
    /// The hardware video encoders the chooser took as qualified (6E Task 31): the kind hands
    /// them to the worker (`extra.qualified`), which opens no other hardware encoder.
    pub qualified: Vec<QualifiedEncoder>,
    /// The video encoders the chooser took as software (`extra.software`): the worker opens
    /// them without a check (the probe row's `hw`, not the backend's own).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub software: Option<Vec<String>>,
}

/// The worker's encoder plan for `params`' template under `caps` (6E Task 31, OD4), as the
/// export chooser takes it: its qualified hardware candidates and the ones it took as software
/// (by the answer's row `hw`, as the preflight read it). No list (`None`) when the chooser
/// refuses (the preflight refuses that first): the worker then goes by its own rule.
pub(crate) fn plan_of(
    params: &RenderParams,
    caps: Option<&MediaCapabilities>,
) -> (Vec<QualifiedEncoder>, Option<Vec<String>>) {
    use fin_media::export::choose::{self, CapsView};
    let view = caps.map_or(CapsView::Static, CapsView::V2);
    let os = fin_media::backend::Os::current();
    match choose::encoders_for(&params.template, &view, os, params.purpose.encode_purpose()) {
        Ok(e) => (e.video.qualified(), Some(e.video.software())),
        Err(_) => (Vec::new(), None),
    }
}

/// `PLAN_MISMATCH {reason: encoderQuality, pool: hwenc}`: the plan needs a hardware encoder
/// (one passed its check after the job's pools were chosen) but the job holds no `hwenc` slot
/// and no software encoder serves the template.
fn no_hwenc_slot(params: &RenderParams) -> CoreError {
    CoreError::new(
        "PLAN_MISMATCH",
        format!(
            "{} needs a hardware encoder, but the job reserved no hardware encoder slot",
            params.template.name
        ),
    )
    .with_details(json!({ "reason": "encoderQuality", "pool": "hwenc" }))
    .with_fix("run `fin render` again: the new job reserves the hardware encoder")
}

/// [`Prepared::size_cap`] of `params` over the facts at the rev.
fn size_cap_of(params: &RenderParams, f: &RenderFacts) -> Result<u64, CoreError> {
    let t = &params.template;
    let res = Size::new(f.resolution.width, f.resolution.height);
    let out = fit::output_size(t, res)?;
    let bps = u64::from(fit::bitrate(t, out, f.range.rate)) + u64::from(t.audio.bitrate);
    Ok(preflight::size_cap(bps, f.range.frames, f.range.rate))
}

fn params_invalid(field: &str, message: String) -> CoreError {
    CoreError::new("JOB_PARAMS_INVALID", message).with_details(json!({ "field": field }))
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

/// The preflight (`export::preflight::check`, the function `fin render --check` answers with)
/// over the facts at `R`, with what `prepare` has: the template and purpose from the params, the
/// capability answer when the kind passes one (else the static tables), and no layer verdicts
/// (6D's, `finisherd`'s to pass; the worker classes every skip by `export::severity` anyway).
/// The destination and its free space are **not** checked here: the job writes only its own
/// `out/`, and `finisherd`'s commit checks the destination (`exists` atomically, the size cap)
/// when the file is moved there (Decision 16), so they are given as unproblematic. The first
/// refusal, in Decision 9's order.
fn preflight_refusal(
    params: &RenderParams,
    f: &RenderFacts,
    caps: Option<&MediaCapabilities>,
) -> Option<CoreError> {
    let pf = PreflightFacts {
        template: params.template.clone(),
        purpose: params.purpose,
        os: None,
        caps: caps.cloned(),
        render: f.clone(),
        destination: DestinationFact {
            file: ExportFile::inside(params.out_name.clone()),
            problem: None,
            free_bytes: u64::MAX,
            server_data_free_bytes: u64::MAX,
        },
        proxies: BTreeSet::new(),
        layers: Vec::new(),
    };
    preflight::check(&pf).refusals.into_iter().next()
}

/// `params`' branch, rev, timeline and range are the ones the kind asked for
/// (`prepareRenderJob`'s arguments, checked before the store is read): `JOB_PARAMS_INVALID
/// {field}` otherwise.
pub fn agrees(
    params: &RenderParams,
    branch: &str,
    rev: u64,
    timeline: &str,
    from: Rational,
    to: Rational,
) -> Result<(), CoreError> {
    for (field, ok) in [
        ("branch", params.branch == branch),
        ("rev", params.rev == rev),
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
/// `input_dir` (the job's `in/`, which must exist); see the module doc. `font_cache`: the job
/// reads the server's font cache (its manifest names it); `m` the server's measurer; `hardware`
/// whether the job holds an `hwenc` slot (without one the plan keeps no hardware encoder, or
/// [`no_hwenc_slot`] when nothing else serves the template).
pub fn prepare(
    r: &Read,
    params: &RenderParams,
    input_dir: &Path,
    font_cache: bool,
    caps: Option<&MediaCapabilities>,
    m: Option<&dyn TextMeasurer>,
    hardware: bool,
) -> Result<Prepared, CoreError> {
    params.check()?;
    let (timeline, from, to) = (params.timeline.as_str(), params.from, params.to);
    agrees(params, &r.branch, r.rev, timeline, from, to)?;
    let f = facts::facts(r, timeline, Some(from), Some(to), m)?;
    if let Some(res) = params.resolution
        && (res.width, res.height) != (f.resolution.width, f.resolution.height)
    {
        return Err(params_invalid(
            "resolution",
            format!(
                "params.resolution {}x{} is not the timeline's {}x{} at rev {}",
                res.width, res.height, f.resolution.width, f.resolution.height, r.rev
            ),
        ));
    }
    // The commit hook's bound counts the range at the params' rate (Task 13 delayed review).
    let rate = f.range.rate;
    match params.rate {
        Some(named) if named != rate => {
            return Err(params_invalid(
                "rate",
                format!(
                    "params.rate {named} is not the timeline's {rate} at rev {}",
                    r.rev
                ),
            ));
        }
        None if rate < Rational::from_int(1) => {
            return Err(params_invalid(
                "rate",
                format!(
                    "timeline {timeline} runs at {rate} fps, below 1: the params must name its rate"
                ),
            ));
        }
        _ => {}
    }
    if let Some(e) = preflight_refusal(params, &f, caps) {
        return Err(e);
    }
    let size_cap = size_cap_of(params, &f)?;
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
    let plan_samples = range
        .sample_frames()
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
    let built = inputs::build_manifest_for(&r.project, &f.refs.assets, &f.refs.fonts, font_cache)?;
    // An original that went between its facts and the manifest's stat fails here, not in the
    // worker.
    let gone: Vec<_> = built
        .manifest
        .assets
        .iter()
        .filter(|a| {
            let loc = &r.project.assets[&a.asset].location;
            super::materialise::original_here(&r.roots, loc, &a.fingerprint).is_err()
        })
        .map(|a| json!({ "asset": a.asset, "reason": "missing" }))
        .collect();
    if !gone.is_empty() {
        return Err(originals_missing(gone));
    }
    let mut out = params.clone();
    out.plan_samples = plan_samples.clone();
    out.audio_plan = Some(audio_plan.clone());
    let (mut qualified, software) = plan_of(params, caps);
    // The job's pools came from an earlier answer (`renderResources`): without an `hwenc` slot
    // no hardware encoder runs, whatever passed its check since (6E Task 31 review).
    if !hardware && !qualified.is_empty() {
        if software.as_ref().is_none_or(Vec::is_empty) {
            return Err(no_hwenc_slot(params));
        }
        qualified.clear();
    }
    out.qualified = qualified.clone();
    out.software = software.clone();
    let snapshot = JobSnapshot::for_worker(r.branch.clone(), r.rev, r.project.clone());
    inputs::write_json(input_dir, "snapshot.json", &snapshot)?;
    inputs::write_json(input_dir, "manifest.json", &built.manifest)?;
    inputs::write_json(input_dir, "inputs.json", &built.inputs)?;
    inputs::write_json(input_dir, "params.json", &out)?;
    Ok(Prepared {
        rev: r.rev,
        plan_samples,
        audio_plan,
        legacy: built.legacy,
        size_cap,
        qualified,
        software,
    })
}
