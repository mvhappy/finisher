//! What an export's mix skips, as Decision 11's codes (`render_audio` module docs), each
//! refusing or warning by [`severity::of`].

use std::collections::{BTreeMap, BTreeSet};

use fin_audio::Mixer;
use fin_audio::listen::stretch_extreme;
use fin_core::CoreError;
use fin_core::eval::AudioPlan;
use fin_media::export::severity::{self, Severity};
use serde_json::json;

/// What a mix of `plan` on `mixer` would skip, checked when the mixer opens: the warnings, or
/// the first that refuses.
pub fn skips(plan: &AudioPlan, mixer: &Mixer) -> Result<Vec<CoreError>, CoreError> {
    let mut all = Vec::new();
    // An export's sources answer an asset they cannot read as an error, so one they leave out
    // was never in the manifest. Pooled sources are keyed `<asset>\0<k>`.
    let missing: BTreeSet<&str> = mixer
        .missing()
        .iter()
        .map(|a| a.split('\0').next().unwrap_or(a))
        .collect();
    if !missing.is_empty() {
        let assets: Vec<_> = missing
            .iter()
            .map(|a| json!({ "asset": a, "reason": "notInManifest" }))
            .collect();
        all.push(
            CoreError::new(
                "ORIGINALS_MISSING",
                "the export has no original of an asset the audio plays",
            )
            .with_details(json!({ "assets": assets })),
        );
    }
    let fx = mixer.skipped_effects();
    if !fx.is_empty() {
        let items: Vec<_> = fx
            .iter()
            .map(|s| json!({ "item": s.item, "effect": s.effect, "kind": s.kind }))
            .collect();
        all.push(
            CoreError::new(
                "AUDIO_EFFECT_UNAVAILABLE",
                format!(
                    "this build does not know the audio effect kind {:?}",
                    fx[0].kind
                ),
            )
            .with_details(json!({ "items": items }))
            .with_fix("update finisher, or remove or disable the effect"),
        );
    }
    let mut seen = BTreeSet::new();
    for it in &plan.items {
        if stretch_extreme(it.speed) && seen.insert(&it.item) {
            all.push(
                CoreError::new(
                    "AUDIO_STRETCH_EXTREME",
                    format!(
                        "item {} plays at speed {}: the time stretch does well only from 1/4 to \
                         4, so it sounds worse",
                        it.item, it.speed
                    ),
                )
                .with_details(json!({ "item": it.item, "speed": it.speed })),
            );
        }
    }
    classify(all)
}

/// What a mix on `mixer` skipped while it played, checked once it ends: the NaN and ±inf source
/// samples heard as silence, one `AUDIO_NON_FINITE {asset, samples}` per asset (as
/// `media.listen`'s `nonFinite`; pooled sources are keyed `<asset>\0<k>`).
pub fn heard(mixer: &Mixer) -> Result<Vec<CoreError>, CoreError> {
    let mut bad: BTreeMap<String, u64> = BTreeMap::new();
    for (key, n) in mixer.non_finite() {
        let asset = key.split('\0').next().unwrap_or(&key).to_string();
        *bad.entry(asset).or_default() += n;
    }
    classify(
        bad.into_iter()
            .map(|(asset, samples)| {
                CoreError::new(
                    "AUDIO_NON_FINITE",
                    format!(
                        "asset {asset} answered {samples} NaN or infinite samples: they play \
                         as silence"
                    ),
                )
                .with_details(json!({ "asset": asset, "samples": samples }))
            })
            .collect(),
    )
}

/// The warnings of `all`, or the first that refuses.
fn classify(all: Vec<CoreError>) -> Result<Vec<CoreError>, CoreError> {
    let (refuse, warn): (Vec<_>, Vec<_>) = all
        .into_iter()
        .partition(|e| severity::of(&e.code) == Severity::Refuse);
    match refuse.into_iter().next() {
        Some(e) => Err(e),
        None => Ok(warn),
    }
}
