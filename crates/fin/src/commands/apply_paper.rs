//! Paper edits in `fin apply` (plan 7G Task 5, Decision 8): `{cmd: "paper", clip, quotes |
//! words, mode, noFillers?}` is another spelling of `fin transcript cut|keep <clip>` (8C Task
//! 20a), planned by [`transcript::plan_from`](crate::commands::transcript::plan_from) into the spec's one
//! transaction: `quotes` are its `--quote`s, `words` its ranges. The clip's own transcript is
//! read (`transcripts::fetch`, every page, validated); a quote is matched in the words the clip
//! shows; `compose::paper_edit` plans the splits and range closes, whose `$cut<g>` gain the
//! edit's index (`$cut1_0`, the right part of the split at the first removed piece). `resolved`
//! is `transcript.cut`'s part (`{clip, mode, ranges: [{fromWord, toWord, text, sourceMs, span?}],
//! cuts: [{fromWord, toWord, span}], artifact, leftBehind?: [{track, captions}], outcome?}`); an
//! edit that removes nothing is `outcome: noop`, and an apply whose every edit is one answers
//! `{kind: noop}`.
//!
//! The transcript is read, never made (D4): with none cached the edit fails with the server's
//! `ARTIFACT_NOT_FOUND {asset, kind}`, the clip in its message, and a fix naming `fin transcript`.
//! Its errors pass `fixes::for_cli` as every other step's do.

use fin_core::CoreError;
use fin_core::compose::PaperMode;
use serde_json::{Value, json};

use super::apply_spec::{Paper, PaperBy};
use crate::commands::Builder;
use crate::commands::builder::with_detail;
use crate::commands::fixes;
use crate::commands::transcript::{self, PaperArgs, TranscriptCmd};
use crate::transcripts::NOT_ANALYZED_FIX;

/// A paper edit's `argsHash` input: `{cmd: "paper", args}`, with `--branch` when given.
pub fn hashed(p: &Paper, branch: Option<&str>) -> Value {
    let mut h = json!({ "cmd": "paper", "args": p.args() });
    if let Some(branch) = branch {
        h["branch"] = json!(branch);
    }
    h
}

/// The `fin transcript cut|keep` the edit spells.
fn as_transcript(p: &Paper) -> TranscriptCmd {
    let (ranges, quote) = match &p.by {
        PaperBy::Words(w) => (w.iter().map(ToString::to_string).collect(), Vec::new()),
        PaperBy::Quotes(q) => (Vec::new(), q.clone()),
    };
    let a = PaperArgs {
        clip: p.clip.clone(),
        ranges,
        quote,
        no_fillers: p.no_fillers,
    };
    match p.mode {
        PaperMode::Cut => TranscriptCmd::Cut(a),
        PaperMode::Keep => TranscriptCmd::Keep(a),
    }
}

/// Plans paper edit `index` into `b`, as `commands::plan` plans a line: its input is recorded,
/// a failure names the edit (`line`) and a lenient build holds it.
pub fn plan(b: &mut Builder<'_>, p: &Paper, index: usize) -> Result<Value, CoreError> {
    let input = hashed(p, b.explicit_branch.as_deref());
    crate::diag::note_input(&input);
    b.inputs.push(input);
    let held = b.holds_error();
    let planned = transcript::plan_from(b, &as_transcript(p), &index.to_string(), false);
    let resolved = match planned.map_err(|e| missing(fixes::for_cli(e), &p.clip)) {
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

/// No transcript of the clip's asset: the server's `ARTIFACT_NOT_FOUND {asset, kind}` (its
/// row's details: the clip is named in the message) with a fix naming `fin transcript`; any
/// other failure as it came.
fn missing(mut e: CoreError, clip: &str) -> CoreError {
    if e.code != "ARTIFACT_NOT_FOUND" {
        return e;
    }
    e.message = format!("clip {clip} has no transcript: {}", e.message);
    e.with_fix(format!(
        "{NOT_ANALYZED_FIX}; once the asset has a transcript, fin transcript show {clip} prints \
         its words and fin apply can cut them"
    ))
}

#[cfg(test)]
#[path = "apply_paper_tests.rs"]
mod tests;
