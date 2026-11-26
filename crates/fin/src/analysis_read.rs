//! Reading an asset's transcript from the server (plan 8C Task 17's read half; Gitea #684
//! decision 8): `analysis.get {asset, kind: transcript, branch}`, **every page** (`cursor` from
//! 0, then each page's `nextCursor` until `null`; every later page is sent with the first page's
//! `contentBlake3` as `expect`, so a transcript replaced mid-read is the server's
//! `ARTIFACT_STALE`), joined by `firstWord`/`firstSegment`/`firstSilence` and checked with 8C's
//! `Transcript::validate` against the page's `durationMs`: an artifact the cache adopted at open
//! is not content-validated, so `fin` checks what it reads (`ANALYSIS_FAILED {stage: read, rule,
//! at?, artifact}`). Pages that do not join are `INTERNAL` (a server defect, never the caller's).
//!
//! It only reads: it never starts an analysis or waits for one (D4). The server's refusals come
//! back unchanged (`ARTIFACT_NOT_FOUND` when the asset has no transcript, `ASSET_NOT_FOUND`, …);
//! a caller adds its own fix (`fin apply`'s paper edits name `fin transcript <clip>`).
//! Shared by `fin apply` (7G Task 5) and `fin transcript` (8C Task 20a).

use fin_core::CoreError;
use fin_core::analysis::Transcript;
use serde_json::{Value, json};

use crate::backend::Backend;

/// A transcript read whole: its artifact ref, content hash and media duration, as the first
/// page gave them.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadTranscript {
    pub artifact: String,
    pub content_blake3: String,
    pub duration_ms: u64,
    pub transcript: Transcript,
}

/// A reply that does not join into the transcript (a server defect).
fn torn(asset: &str, why: &str) -> CoreError {
    CoreError::new(
        "INTERNAL",
        format!("the transcript of asset {asset} came back in pages that do not join: {why}"),
    )
    .with_details(json!({ "asset": asset, "rpc": "analysis.get" }))
}

/// `ANALYSIS_FAILED {stage: read}` for a joined transcript 8C's rules refuse.
fn invalid(artifact: &str, e: &CoreError) -> CoreError {
    let rule = e.details.get("rule").cloned().unwrap_or(json!("json"));
    let mut details = json!({ "stage": "read", "artifact": artifact, "rule": rule });
    if let Some(at) = e.details.get("at") {
        details["at"] = at.clone();
    }
    CoreError::new(
        "ANALYSIS_FAILED",
        format!(
            "the cached artifact {artifact} is not a valid transcript: {}",
            e.message
        ),
    )
    .with_details(details)
    .with_fix("analyze the clip again: this transcript cannot be used")
}

/// The whole transcript of `asset` on `branch` (module docs).
pub fn transcript(
    backend: &dyn Backend,
    branch: &str,
    asset: &str,
) -> Result<ReadTranscript, CoreError> {
    let mut cursor = 0u64;
    let mut first: Option<(Value, Transcript)> = None;
    loop {
        let mut payload =
            json!({ "asset": asset, "kind": "transcript", "branch": branch, "cursor": cursor });
        if let Some((head, _)) = &first {
            payload["expect"] = head["contentBlake3"].clone();
        }
        let page = backend.project_call("analysis.get", payload)?;
        let part: Transcript = serde_json::from_value(page["transcript"].clone())
            .map_err(|e| torn(asset, &format!("a page is not a transcript slice: {e}")))?;
        let at = |key: &str| page[key].as_u64().map(|n| n as usize);
        match &mut first {
            None => {
                let starts = [at("firstWord"), at("firstSegment"), at("firstSilence")];
                if starts != [Some(0); 3] || page["contentBlake3"].as_str().is_none() {
                    return Err(torn(asset, "the first page does not start the transcript"));
                }
                first = Some((page.clone(), part));
            }
            Some((head, t)) => {
                let joins = at("firstWord") == Some(t.words.len())
                    && at("firstSegment") == Some(t.segments.len())
                    && at("firstSilence") == Some(t.silences.len())
                    && page["artifact"] == head["artifact"]
                    && page["contentBlake3"] == head["contentBlake3"];
                if !joins {
                    let why = format!("the page at cursor {cursor} does not follow the last");
                    return Err(torn(asset, &why));
                }
                t.words.extend(part.words);
                t.segments.extend(part.segments);
                t.silences.extend(part.silences);
            }
        }
        match page["nextCursor"].as_u64() {
            Some(next) if next > cursor => cursor = next,
            None if page["nextCursor"].is_null() => break,
            _ => {
                let why = format!("nextCursor {} after cursor {cursor}", page["nextCursor"]);
                return Err(torn(asset, &why));
            }
        }
    }
    let (head, t) = first.expect("the loop reads one page at least");
    let artifact = head["artifact"].as_str().unwrap_or_default().to_string();
    if head["wordCount"].as_u64() != Some(t.words.len() as u64) {
        return Err(torn(asset, "the pages hold another number of words than wordCount"));
    }
    let duration_ms = head["durationMs"]
        .as_u64()
        .ok_or_else(|| torn(asset, "the first page has no durationMs"))?;
    t.validate(duration_ms).map_err(|e| invalid(&artifact, &e))?;
    Ok(ReadTranscript {
        artifact,
        content_blake3: head["contentBlake3"].as_str().unwrap_or_default().to_string(),
        duration_ms,
        transcript: t,
    })
}

#[cfg(test)]
#[path = "analysis_read_tests.rs"]
mod tests;
