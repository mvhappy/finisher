//! `media.listen` v1 (plan 6C Task 21, Decision 21; sub-project 6 spec §8.7): loudness, peaks,
//! clipping, silences and the loudest moments of a range of a timeline, per track and for the
//! mix, cold.
//!
//! 1. **The plan** comes from `in/snapshot.json` only: every 10 s window of the range is
//!    evaluated (`eval_audio`) and its BLAKE3 compared with the host's plan sample
//!    (`PLAN_MISMATCH` on any difference or a missing sample), then the whole range's plan is
//!    the one mixed.
//! 2. **Sources** (`mix_sources.rs`, [`Mode::Listen`]), decided once per asset for the whole
//!    job: an asset with a `pcm48` entry in the manifest's `pcm` that verifies (every chunk's
//!    size and BLAKE3) is read from it (`CachedSource`, one per mix: random access); otherwise
//!    its original is decoded (`fin-library`'s no-follow opener, then `AudioReader` → canonical
//!    → 48 kHz) through a **pool of decoders per asset** within a mix: a `DecodedSource` reads
//!    forward only, so an item takes, at its first read, an idle decoder not past it (opening
//!    one only when none is free), and gives it back when it ends. An entry that verified but
//!    no longer opens falls back to the decode. An asset with neither is silent and noted
//!    `missingSource {asset, reason}`.
//! 3. **The mixes:** the master bus and one per track (that track's items alone; a nested
//!    timeline's items count for the track their compound clip is on), each a `fin_audio::listen`
//!    pass, rendered in lockstep in blocks of one second: progress after each, cancel between
//!    them. Nothing is normalised: `fin listen` reports, it does not change.
//! 4. **Notes:** `STRETCH_EXTREME {item, speed}` for an item WSOLA cannot do well,
//!    `skippedEffect {item, effect, kind}` for an effect this engine does not know,
//!    `nonFinite {asset, samples}` for NaN or ±inf samples heard as silence (RENDER-2).
//!
//! Nothing is written to `out/`; the answer is the job's result ([`ListenResult`]).

use std::collections::{BTreeMap, BTreeSet};

use fin_audio::listen::{Pass, filter_plan, range, stretch_extreme};
use fin_core::eval::{AudioItem, AudioPlan, eval_audio};
use fin_core::events::payloads::RenderPhase;
use fin_core::{Project, Rational};
use fin_jobs::worker::JobCtx;
use fin_jobs::{JobError, Progress, ProgressUnit, StartJob};
use fin_media::jobs::{
    JobSnapshot, ListenJobStats, ListenNote, ListenParams, ListenResult, ListenTrack,
    MANIFEST_VERSION, RenderManifest, audio_plan_hash, listen_windows,
};
use serde_json::{Value, json};

use super::diag::{AudioFacts, audio_media};
use super::inputs::{self, MANIFEST_CAP, SNAPSHOT_CAP};
#[cfg(test)]
use super::mix_sources::Verdict;
use super::mix_sources::{Mode, Opener};
use super::{Warm, job_error};

/// Frames mixed between two progress reports (and cancel checks): one second.
const BLOCK: usize = 48_000;

fn mismatch(t: Rational, want: Option<&str>, got: &str) -> JobError {
    let reason = if want.is_some() { "hash" } else { "noSample" };
    JobError::new(
        "PLAN_MISMATCH",
        format!("the worker's audio plan at {t} differs from the host's ({reason})"),
    )
    .with_details(json!({ "at": t, "reason": reason, "want": want, "got": got }))
}

/// Every window's plan against its sample (module docs, step 1).
fn check_samples(project: &Project, p: &ListenParams) -> Result<(), JobError> {
    for (a, b) in listen_windows(p.from, p.to).map_err(job_error)? {
        let hash = audio_plan_hash(&eval_audio(project, &p.timeline, a, b).map_err(job_error)?);
        let want = p.sample(a).map(|s| s.blake3.as_str());
        if want != Some(hash.as_str()) {
            return Err(mismatch(a, want, &hash));
        }
    }
    Ok(())
}

/// The track of the measured timeline an item sounds on: its own, or for a nested timeline's
/// item, the track of the compound clip it sounds through (`via[0]`).
fn outer_track(project: &Project, timeline: &str, item: &AudioItem) -> String {
    let Some(outer) = item.via.first() else {
        return item.track.clone();
    };
    project
        .timelines
        .iter()
        .find(|t| t.id == timeline)
        .and_then(|t| {
            t.tracks
                .iter()
                .find(|tr| tr.items.iter().any(|i| &i.id == outer))
        })
        .map_or_else(|| item.track.clone(), |tr| tr.id.clone())
}

/// The tracks with items in `plan`, in the timeline's order (any the timeline does not list
/// after them, in plan order).
fn tracks_of(project: &Project, timeline: &str, plan: &AudioPlan) -> Vec<String> {
    let used: Vec<String> = plan
        .items
        .iter()
        .map(|i| outer_track(project, timeline, i))
        .collect();
    let mut out: Vec<String> = project
        .timelines
        .iter()
        .find(|t| t.id == timeline)
        .map(|t| {
            t.tracks
                .iter()
                .filter(|tr| used.contains(&tr.id))
                .map(|tr| tr.id.clone())
                .collect()
        })
        .unwrap_or_default();
    for t in used {
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// Test builds only, after each block: an asset whose fingerprint names `Slow` (`fp_faults`)
/// makes the worker wait 300 ms, `Crash` aborts it (a listen that runs long enough to cancel,
/// and one that fails: the pins' release on every end).
#[cfg(feature = "test-hooks")]
fn test_block(manifest: &RenderManifest) {
    use super::fp_faults::{FpFault, fault_of};
    for a in &manifest.assets {
        match fault_of(&a.fingerprint) {
            Some(FpFault::Slow) => std::thread::sleep(std::time::Duration::from_millis(300)),
            Some(FpFault::Crash) => std::process::abort(),
            _ => {}
        }
    }
}

#[cfg(not(feature = "test-hooks"))]
fn test_block(_: &RenderManifest) {}

fn notes_of(plan: &AudioPlan, mix: &Pass, missing: &BTreeMap<String, String>) -> Vec<ListenNote> {
    let mut notes: Vec<ListenNote> = missing
        .iter()
        .map(|(asset, reason)| ListenNote::MissingSource {
            asset: asset.clone(),
            reason: reason.clone(),
        })
        .collect();
    let mut seen = BTreeSet::new();
    for it in &plan.items {
        if stretch_extreme(it.speed) && seen.insert(it.item.clone()) {
            notes.push(ListenNote::StretchExtreme {
                item: it.item.clone(),
                speed: it.speed,
            });
        }
    }
    notes.extend(
        mix.mixer()
            .skipped_effects()
            .iter()
            .map(|s| ListenNote::SkippedEffect {
                item: s.item.clone(),
                effect: s.effect.clone(),
                kind: s.kind.clone(),
            }),
    );
    // Pooled decoders are keyed `<asset>\0<k>`: one note per asset.
    let mut bad: BTreeMap<String, u64> = BTreeMap::new();
    for (key, n) in mix.mixer().non_finite() {
        let asset = key.split('\0').next().unwrap_or(&key).to_string();
        *bad.entry(asset).or_default() += n;
    }
    notes.extend(
        bad.into_iter()
            .map(|(asset, samples)| ListenNote::NonFinite { asset, samples }),
    );
    notes
}

pub fn run(job: &StartJob, ctx: &mut JobCtx<'_>, warm: &mut Warm) -> Result<Value, JobError> {
    let mut p: ListenParams = serde_json::from_value(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    p.check().map_err(job_error)?;
    // As `media.look`: the samples `prepare` computed win over any in the params.
    if let Some(samples) = job.extra.as_ref().and_then(|e| e.get("planSamples")) {
        p.plan_samples = serde_json::from_value(samples.clone())
            .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("extra.planSamples: {e}")))?;
    }
    let dir = inputs::job_dir(ctx)?;
    let snapshot: JobSnapshot = inputs::read_json(ctx, &dir, "in/snapshot.json", SNAPSHOT_CAP)?;
    let manifest: RenderManifest = inputs::read_json(ctx, &dir, "in/manifest.json", MANIFEST_CAP)?;
    if manifest.version != MANIFEST_VERSION {
        return Err(JobError::new(
            "JOB_INPUT_INVALID",
            format!(
                "manifest version {} (this worker reads {MANIFEST_VERSION})",
                manifest.version
            ),
        )
        .with_details(json!({ "file": "in/manifest.json", "version": manifest.version })));
    }
    let project = &snapshot.project;
    check_samples(project, &p)?;
    let plan = eval_audio(project, &p.timeline, p.from, p.to).map_err(job_error)?;
    let tracks = tracks_of(project, &p.timeline, &plan);
    let mut opener = Opener::new(&manifest, warm.sources.confined(), Mode::Listen);
    let (mix_plan, mix_sources) = opener.sources(&plan).map_err(job_error)?;
    let mut mix = Pass::new(&mix_plan, mix_sources).map_err(job_error)?;
    let mut passes = Vec::with_capacity(tracks.len());
    for t in &tracks {
        let only = filter_plan(&plan, |i| &outer_track(project, &p.timeline, i) == t);
        let (only, sources) = opener.sources(&only).map_err(job_error)?;
        passes.push(Pass::new(&only, sources).map_err(job_error)?);
    }
    let (start, end) = range(&plan).map_err(job_error)?;
    let total = (end - start) as u64;
    let mut done = 0u64;
    let mixing = std::time::Instant::now();
    while done < total {
        if ctx.cancelled().is_some() {
            return Err(JobError::cancelled());
        }
        let n = (total - done).min(BLOCK as u64) as usize;
        mix.render(n).map_err(job_error)?;
        for pass in &mut passes {
            pass.render(n).map_err(job_error)?;
        }
        done += n as u64;
        test_block(&manifest);
        let mut pr = Progress::new(done as f64, ProgressUnit::Frames);
        pr.total = Some(total as f64);
        pr.phase = Some("mix".into());
        ctx.progress(pr);
    }
    let notes = notes_of(&plan, &mix, &opener.missing());
    let mut stats = ListenJobStats {
        sources_from_cache: opener.count(true),
        sources_decoded: opener.count(false),
        media: None,
    };
    if ctx.diagnostics() {
        let micros = u64::try_from(mixing.elapsed().as_micros()).unwrap_or(u64::MAX);
        // The whole pass (lazy decodes included) is one `Mix` sample, filed under the first source
        // that was decoded rather than read from pcm48 (`none` when every source was cached): a
        // render.stats row has one backend, and a multi-codec mix has no better single one.
        let (codec, backend) = opener.decoded_via.unwrap_or(("pcm", "none"));
        warm.render_stats.record(RenderPhase::Mix, backend, micros);
        stats.media = Some(audio_media(&AudioFacts {
            codec,
            backend,
            samples: total,
            rate: 48_000,
            wall_micros: micros,
            cache_hit: stats.sources_decoded == 0 && stats.sources_from_cache > 0,
        }));
    }
    let result = ListenResult {
        timeline: p.timeline.clone(),
        rev: snapshot.rev,
        from: p.from,
        to: p.to,
        mix: mix.finish(),
        tracks: tracks
            .into_iter()
            .zip(passes)
            .map(|(track, pass)| ListenTrack {
                track,
                stats: pass.finish(),
            })
            .collect(),
        notes,
        stats,
    };
    Ok(serde_json::to_value(result).expect("a result serialises"))
}

#[cfg(test)]
#[path = "listen_tests.rs"]
mod tests;
