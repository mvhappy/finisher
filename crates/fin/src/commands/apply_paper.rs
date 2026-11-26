//! Paper edits in `fin apply` (plan 7G Task 5, Decision 8): `{cmd: "paper", clip, quotes |
//! words, mode, noFillers?}` cuts (or keeps) words of one clip by **that clip's** transcript.
//!
//! The transcript is read, never made: [`crate::analysis_read::transcript`] reads the clip's
//! asset's transcript on the builder's branch, every page, and checks it with 8C's rules (shared
//! with `fin transcript`, 8C Task 20a). No transcript is the server's `ARTIFACT_NOT_FOUND` with a
//! fix naming `fin transcript <clip>`: `apply` never starts an analysis or waits for one (D4). A
//! transcript is read once per asset per run.
//!
//! Quotes resolve with 8C's `find_quote` within the words the clip shows, word ranges were
//! parsed with the spec (`parse_words`); `compose::paper_edit` checks the ranges against the
//! clip and plans the splits and ripple deletes, pushed like any composed step (its `$cut<k>`
//! gain the edit's index: `$cut2_0`). `resolved` is `{clip, mode, noFillers?, ranges: [{words:
//! "w:a..w:b", quote, sourceMs, timeline}], removed: [{words, timeline}], outcome?}`, `quote`
//! being the matched words' display text.

use std::collections::BTreeMap;

use fin_core::CoreError;
use fin_core::analysis::{Transcript, WordRange, clip_span, find_quote};
use fin_core::compose::{PaperMode, paper_edit};
use serde_json::{Value, json};

use super::apply_spec::{Paper, PaperBy};
use crate::analysis_read;
use crate::commands::Builder;
use crate::commands::builder::{rename_json, with_detail};

/// The transcripts read in this run, by asset id.
pub type Read = BTreeMap<String, Transcript>;

/// A paper edit's `argsHash` input: `{cmd: "paper", args}`, with `--branch` when given.
pub fn hashed(p: &Paper, branch: Option<&str>) -> Value {
    let mut h = json!({ "cmd": "paper", "args": p.args() });
    if let Some(branch) = branch {
        h["branch"] = json!(branch);
    }
    h
}

/// Plans paper edit `index` into `b`, as `commands::plan` plans a line: its input is recorded,
/// a failure names the edit (`line`) and a lenient build holds it.
pub fn plan(b: &mut Builder<'_>, p: &Paper, index: usize, read: &mut Read) -> Result<Value, CoreError> {
    let input = hashed(p, b.explicit_branch.as_deref());
    crate::diag::note_input(&input);
    b.inputs.push(input);
    let held = b.holds_error();
    let resolved = match planned(b, p, index, read) {
        Ok(r) => r,
        Err(e) => {
            b.defer_step(with_detail(e, "line", json!(index)))?;
            Value::Null
        }
    };
    b.tag_step(b.inputs.len() - 1);
    b.tag_line(index);
    if !held {
        b.detail_held("line", json!(index));
    }
    Ok(resolved)
}

fn planned(b: &mut Builder<'_>, p: &Paper, index: usize, read: &mut Read) -> Result<Value, CoreError> {
    let clip = b.id(&p.clip);
    let (_, _, item) = crate::addr::item(&b.work, &clip)?;
    // Only a clip has a source window (else `INVALID_OP`), checked before anything is read.
    let window = clip_span(item)?;
    let fin_core::ItemBody::Clip { asset, .. } = &item.body else {
        unreachable!("clip_span accepts only a clip");
    };
    let asset = asset.clone();
    if !read.contains_key(&asset) {
        let t = analysis_read::transcript(b.backend, b.branch(), &asset)
            .map_err(|e| missing(e, &p.clip))?;
        read.insert(asset.clone(), t.transcript);
    }
    let t = &read[&asset];
    let ranges: Vec<WordRange> = match &p.by {
        PaperBy::Words(w) => w.clone(),
        PaperBy::Quotes(q) => q
            .iter()
            .map(|q| find_quote(t, Some(window), q))
            .collect::<Result<_, _>>()?,
    };
    let composed = paper_edit(&b.work, &clip, t, &ranges, p.mode, p.no_fillers)?;
    let names = b.push_composed(composed.ops, &index.to_string())?;
    let mut echo = composed.echo;
    rename_json(&mut echo, &names);
    Ok(resolved(p, &echo))
}

/// `w:a..w:b` of an echo's `[a, b]`.
fn words(v: &Value) -> Value {
    let at = |i: usize| v[i].as_u64().and_then(|n| u32::try_from(n).ok());
    match (at(0), at(1)) {
        (Some(first), Some(last)) => json!(WordRange { first, last }.to_string()),
        _ => v.clone(),
    }
}

/// The edit's `resolved` from `paper_edit`'s echo (module docs).
fn resolved(p: &Paper, echo: &Value) -> Value {
    let list = |key: &str| -> Vec<Value> { echo[key].as_array().cloned().unwrap_or_default() };
    let ranges: Vec<Value> = list("ranges")
        .iter()
        .map(|r| {
            let mut out = json!({ "words": words(&r["words"]), "quote": r["text"],
                                  "sourceMs": r["sourceMs"] });
            if let Some(tl) = r.get("timeline") {
                out["timeline"] = tl.clone();
            }
            out
        })
        .collect();
    let removed: Vec<Value> = list("removed")
        .iter()
        .map(|r| json!({ "words": words(&r["words"]), "timeline": r["timeline"] }))
        .collect();
    let mode = match p.mode {
        PaperMode::Cut => "cut",
        PaperMode::Keep => "keep",
    };
    let mut out = json!({ "clip": p.clip, "mode": mode, "ranges": ranges, "removed": removed });
    if p.no_fillers {
        out["noFillers"] = json!(true);
    }
    if let Some(o) = echo.get("outcome") {
        out["outcome"] = o.clone();
    }
    out
}

/// No transcript of the clip's asset: the server's `ARTIFACT_NOT_FOUND`, with the clip and a
/// fix naming `fin transcript` (8C Task 20a).
fn missing(mut e: CoreError, clip: &str) -> CoreError {
    if e.code != "ARTIFACT_NOT_FOUND" {
        return e;
    }
    if let Some(map) = e.details.as_object_mut() {
        map.insert("clip".into(), json!(clip));
    }
    e.message = format!("clip {clip} has no transcript: {}", e.message);
    e.with_fix(format!(
        "run fin transcript {clip} to make the clip's transcript, then fin apply again"
    ))
}

#[cfg(test)]
#[path = "apply_paper_tests.rs"]
mod tests;
