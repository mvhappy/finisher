//! `fin caption import --from-transcript <clip>` and `fin caption resync <capN>…` (plan 8C
//! Decision 22, Task 20a): the transcript builders of fin-core (`captions_from_transcript`,
//! `caption_resync`), fed by [`crate::transcripts::fetch`] (every page, validated).
//!
//! **Import** reads the clip's transcript (its asset's, on the branch) and makes one caption block
//! per run of the words the clip shows (`--range` narrows them), at the clip's timeline times; each
//! block's `source` cites the artifact and its words. A clip showing no word answers `noop`.
//!
//! **Resync** reads, per caption, the artifact its `source` cites (by ref: a commit naming it made
//! it serve the project) and the newest transcript of the asset that artifact was made from (the
//! project's first asset of that fingerprint; none: the cited one). The same artifact re-derives
//! the words; another is remapped by time. A cited artifact the project cannot read is
//! `ARTIFACT_STALE {artifact, item}`. Each changed caption is one `caption.setWords`; when none
//! changes the answer is `noop` (owner question 8 (a)). A caption with no source (a merged one:
//! a merge drops it since model schema 13, owner decision 2026-11-27, #728; or one typed) is
//! skipped as `{item, outcome: "noop", reason: "noSource"}`.

use std::collections::BTreeMap;

use fin_core::analysis::parse_words;
use fin_core::compose::{caption_resync, captions_from_transcript};
use fin_core::{CoreError, ItemBody};
use serde_json::{Value, json};

use super::super::Builder;
use super::super::builder::rename_json;
use super::super::transcript::{clip_transcript, words_out};
use super::{ImportArgs, ResyncArgs, cap_names};
use crate::addr;
use crate::transcripts::{Fetched, TranscriptOf, fetch};

pub(super) fn plan_import(
    b: &mut Builder<'_>,
    a: &ImportArgs,
    clip: &str,
    suffix: &str,
) -> Result<Value, CoreError> {
    let track = b.id(&a.track);
    addr::track(&b.work, &track)?;
    let clip_id = b.id(clip);
    let range = a.range.as_deref().map(parse_words).transpose()?;
    let fetched = clip_transcript(b, &clip_id, false)?;
    let style = b.id(&a.style);
    let composed = captions_from_transcript(
        &b.work,
        &clip_id,
        &fetched.transcript,
        &fetched.artifact,
        range,
        &track,
        &style,
    )?;
    let (_, _, item) = addr::item(&b.work, &clip_id)?;
    let at = item.start;
    let names = b.push_composed(composed.ops, suffix)?;
    let mut echo = composed.echo;
    rename_json(&mut echo, &names);
    let shown = echo["words"].clone();
    let words = shown["words"].as_array().map_or(0, |w| {
        w[1].as_u64().unwrap_or(0) + 1 - w[0].as_u64().unwrap_or(0)
    });
    let range = if shown.is_null() {
        Value::Null
    } else {
        words_out(&shown)
    };
    let mut resolved = json!({
        "track": a.track, "at": at, "style": echo["style"], "words": words,
        "items": cap_names(&echo, &names), "mode": echo["mode"], "blocks": echo["blocks"],
        "fromTranscript": { "clip": clip, "artifact": echo["artifact"], "range": range },
    });
    if echo["blocks"] == 0 {
        resolved["outcome"] = json!("noop");
    }
    Ok(resolved)
}

/// `ARTIFACT_STALE {artifact, item}`: caption `item` cites `artifact`, which the project
/// cannot read.
fn cited_gone(item: &str, artifact: &str) -> CoreError {
    CoreError::new(
        "ARTIFACT_STALE",
        format!("caption {item} cites transcript {artifact}, which this project cannot read"),
    )
    .with_details(json!({ "artifact": artifact, "item": item }))
    .with_fix("re-create the captions with fin caption import --from-transcript")
}

/// Transcripts read once per command: by ref and by asset.
#[derive(Default)]
struct Read {
    by_ref: BTreeMap<String, Fetched>,
    by_asset: BTreeMap<String, Fetched>,
}

pub(super) fn plan_resync(
    b: &mut Builder<'_>,
    a: &ResyncArgs,
    suffix: &str,
) -> Result<Value, CoreError> {
    let mut read = Read::default();
    let mut echoes = Vec::with_capacity(a.items.len());
    for name in &a.items {
        let id = b.id(name);
        let (_, _, it) = addr::item(&b.work, &id)?;
        let ItemBody::Caption { block } = &it.body else {
            return Err(
                CoreError::new("INVALID_OP", format!("{name} is not a caption"))
                    .with_details(json!({ "item": name }))
                    .with_fix("name caption items (capN)"),
            );
        };
        let Some(cited) = block.source.as_ref().map(|s| s.artifact.clone()) else {
            echoes.push(json!({ "item": name, "outcome": "noop", "reason": "noSource" }));
            continue;
        };
        if !read.by_ref.contains_key(&cited) {
            let got = match fetch(b.backend, TranscriptOf::Ref(&cited)) {
                Err(e) if e.code == "ARTIFACT_NOT_FOUND" => return Err(cited_gone(name, &cited)),
                r => r?,
            };
            read.by_ref.insert(cited.clone(), got);
        }
        let original = &read.by_ref[&cited];
        let fingerprint = original.head["fingerprint"].as_str().unwrap_or_default();
        let asset = (b.work.assets.iter())
            .find(|(_, x)| x.fingerprint == fingerprint)
            .map(|(k, _)| k.clone());
        let current = match asset {
            Some(asset) => {
                if !read.by_asset.contains_key(&asset) {
                    let of = TranscriptOf::Asset {
                        asset: &asset,
                        branch: b.branch(),
                    };
                    let got = fetch(b.backend, of)?;
                    read.by_asset.insert(asset.clone(), got);
                }
                &read.by_asset[&asset]
            }
            None => original,
        };
        let given = (current.artifact != original.artifact)
            .then_some((&original.artifact, &original.transcript));
        let composed = caption_resync(&b.work, &id, &current.transcript, &current.artifact, given)?;
        let names = b.push_composed(composed.ops, suffix)?;
        let mut echo = composed.echo;
        rename_json(&mut echo, &names);
        let mut out = json!({ "item": name, "artifact": echo["artifact"], "from": echo["from"],
                              "remapped": echo["remapped"], "range": words_out(&echo["words"]) });
        if echo["outcome"] == "noop" {
            out["outcome"] = json!("noop");
        }
        echoes.push(out);
    }
    let mut resolved = json!({ "captions": echoes });
    if echoes_all_noop(&resolved["captions"]) {
        resolved["outcome"] = json!("noop");
    }
    Ok(resolved)
}

fn echoes_all_noop(items: &Value) -> bool {
    items
        .as_array()
        .is_some_and(|a| a.iter().all(|e| e["outcome"] == "noop"))
}
