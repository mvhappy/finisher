//! Reading a whole transcript from the server's analysis cache (plan 8C Task 20a; Gitea #684
//! decision 8). The one place `fin` reads one: `fin transcript`, `fin caption import
//! --from-transcript`, `fin caption resync` and `fin apply`'s paper edits (7G Task 5) all call
//! [`fetch`].
//!
//! `analysis.get` answers a transcript in pages bounded in bytes (8C Task 17, read half): each
//! page a slice of the stored transcript (`transcript`: its language, models and the page's
//! words, segments and silences, segments keeping the transcript's word indices) from `cursor`,
//! with `firstWord`, `firstSegment` and `firstSilence` saying where its items start and
//! `nextCursor` the next page's cursor (`null` after the last). The first page is asked for as
//! given (by an asset and the kind, or by ref); every later one by the ref the first answered,
//! with its `contentBlake3` as `expect`, so the pages are of one artifact (a change between
//! them is `ARTIFACT_STALE {reason: content}`). Each page must start where the last ended.
//!
//! An artifact the cache adopted at open is not content-validated by the host, so `fin` runs
//! [`Transcript::validate`] on what it reads: each page's words and silences as they arrive
//! ([`check_page`]), then the whole transcript. A failure is `ANALYSIS_FAILED {stage: read,
//! rule, at?, artifact}`, as the server's own read answers, with no text of the artifact in it.
//!
//! No analysis is started here: with no cached transcript the answer is the server's
//! `ARTIFACT_NOT_FOUND {asset, kind}` with [`NOT_ANALYZED_FIX`]. `fin transcript` starts one on
//! that miss (`crate::commands::analysis_run::transcript`, 8C Task 20b), then reads it here by ref; the
//! other readers (`fin caption import --from-transcript`, `fin caption resync`, `fin apply`'s
//! paper edits) only read.

use fin_core::CoreError;
use fin_core::analysis::{ArtifactRef, MAX_JSON_BYTES, Segment, Transcript};
use serde_json::{Value, json};

use crate::backend::Backend;

/// The largest page `fin` asks for (`analysis.get`'s `maxBytes` ceiling, 8C Task 17).
pub const PAGE_BYTES: u64 = 768_000;
/// Pages read before giving up: the stored transcript is at most 64 MiB and a page holds at least
/// 64 KiB of it (the server's floor), or one item.
const MAX_PAGES: usize = MAX_JSON_BYTES / (64 << 10) + 2;

/// Which transcript to read.
#[derive(Clone, Copy, Debug)]
pub enum TranscriptOf<'a> {
    /// The newest transcript of the asset's fingerprint, as the asset is on `branch`.
    Asset { asset: &'a str, branch: &'a str },
    /// An artifact serving the project (`ar:transcript:<hex16>`).
    Ref(&'a str),
}

/// A transcript as read and validated.
#[derive(Debug, Clone)]
pub struct Fetched {
    pub artifact: ArtifactRef,
    /// The first page's fields but `transcript` (`fingerprint`, `contentBlake3`, `durationMs`,
    /// `analyzer`, `analyzerVersion`, `wordCount`, …).
    pub head: Value,
    pub transcript: Transcript,
}

/// The fix of a missing transcript for a command that only reads.
pub const NOT_ANALYZED_FIX: &str = "no transcript of this asset is cached: fin transcript show \
     <clip|asset> (or fin analysis run) analyzes it first; fin analysis status lists the ones \
     there are";

/// `ANALYSIS_FAILED {stage: read, rule, at?, artifact}`: what `fin` will not use.
pub fn read_failed(artifact: &str, rule: &str, at: Option<&Value>, message: String) -> CoreError {
    let mut details = json!({ "stage": "read", "rule": rule, "artifact": artifact });
    if let Some(at) = at.filter(|a| !a.is_null()) {
        details["at"] = at.clone();
    }
    CoreError::new("ANALYSIS_FAILED", message)
        .with_details(details)
        .with_fix("the cached transcript is not usable; analyze the asset again")
}

/// A validation failure of fin-core's (`PLUGIN_OUTPUT_INVALID {rule, at}`) as a read failure.
fn invalid(artifact: &str, e: CoreError) -> CoreError {
    let rule = e.details["rule"].as_str().unwrap_or("schema").to_string();
    read_failed(
        artifact,
        &rule,
        e.details.get("at"),
        format!("transcript {artifact} fails validation ({rule})"),
    )
}

/// Checks a page on its own: its words and silences by [`Transcript::validate`]'s rules
/// (under one segment spanning them), and each segment's span and word range against the whole
/// transcript's `word_count`; `first` is where its words, segments and silences start, so a
/// failure's `at` points into the whole transcript. The joined transcript is validated again.
pub fn check_page(
    artifact: &str,
    page: &Transcript,
    first: [u64; 3],
    word_count: u64,
    duration_ms: u64,
) -> Result<(), CoreError> {
    let mut alone = Transcript {
        segments: Vec::new(),
        ..page.clone()
    };
    if let (Some(first), Some(last)) = (page.words.first(), page.words.last()) {
        let n = u32::try_from(page.words.len()).unwrap_or(u32::MAX);
        alone.segments.push(Segment {
            start_ms: first.start_ms,
            end_ms: last.end_ms.max(first.start_ms),
            words: [0, n],
        });
    }
    alone.validate(duration_ms).map_err(|mut e| {
        if let Some(at) = e.details["at"].as_str().map(|a| shifted(a, first)) {
            e.details["at"] = json!(at);
        }
        invalid(artifact, e)
    })?;
    for (i, s) in page.segments.iter().enumerate() {
        let [a, b] = s.words.map(u64::from);
        if s.start_ms > s.end_ms || s.end_ms > duration_ms || a >= b || b > word_count {
            return Err(read_failed(
                artifact,
                "segment",
                Some(&json!(format!("/segments/{}", first[1] + i as u64))),
                format!("transcript {artifact} has a segment outside its words or time"),
            ));
        }
    }
    Ok(())
}

/// A page's pointer `/words/<i>…` or `/silences/<i>…` as a pointer into the whole transcript.
fn shifted(at: &str, first: [u64; 3]) -> String {
    for (key, by) in [("/words/", first[0]), ("/silences/", first[2])] {
        if let Some(rest) = at.strip_prefix(key) {
            let (n, tail) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
            if let Ok(n) = n.parse::<u64>() {
                return format!("{key}{}{tail}", n + by);
            }
        }
    }
    at.to_string()
}

/// A page that does not continue the read (`rule: page`).
fn out_of_step(artifact: &str, what: &str) -> CoreError {
    read_failed(
        artifact,
        "page",
        None,
        format!("analysis.get answered a page of {artifact} out of step ({what})"),
    )
}

/// Reads every page of the transcript `of` names and validates it (module docs).
pub fn fetch(backend: &dyn Backend, of: TranscriptOf<'_>) -> Result<Fetched, CoreError> {
    let first_ask = match of {
        TranscriptOf::Asset { asset, branch } => {
            json!({ "asset": asset, "kind": "transcript", "branch": branch, "maxBytes": PAGE_BYTES })
        }
        TranscriptOf::Ref(r) => json!({ "ref": r, "maxBytes": PAGE_BYTES }),
    };
    let mut page = backend
        .project_call("analysis.get", first_ask)
        .map_err(|e| missing(e, of))?;
    let artifact = page["artifact"].as_str().unwrap_or_default().to_string();
    let parsed = ArtifactRef::parse(&artifact).map_err(|_| out_of_step(&artifact, "artifact"))?;
    if page["kind"] != "transcript" {
        return Err(out_of_step(&artifact, "kind"));
    }
    let content = page["contentBlake3"].clone();
    let word_count = page["wordCount"].as_u64().unwrap_or(u64::MAX);
    let duration_ms = page["durationMs"]
        .as_u64()
        .ok_or_else(|| out_of_step(&artifact, "durationMs"))?;
    let mut whole: Option<Transcript> = None;
    let mut cursor = 0u64;
    for _ in 0..MAX_PAGES {
        if page["artifact"] != artifact.as_str() || page["contentBlake3"] != content {
            return Err(out_of_step(&artifact, "artifact"));
        }
        if page["cursor"].as_u64() != Some(cursor) || page["wordCount"].as_u64() != Some(word_count)
        {
            return Err(out_of_step(&artifact, "cursor"));
        }
        let slice: Transcript = serde_json::from_value(page["transcript"].take()).map_err(|e| {
            read_failed(
                &artifact,
                "json",
                None,
                format!("a page does not parse: {e}"),
            )
        })?;
        let at = ["firstWord", "firstSegment", "firstSilence"].map(|k| page[k].as_u64());
        let first = at.map(|n| n.unwrap_or(0));
        check_page(&artifact, &slice, first, word_count, duration_ms)?;
        let t = whole.get_or_insert_with(|| Transcript {
            words: Vec::new(),
            segments: Vec::new(),
            silences: Vec::new(),
            ..slice.clone()
        });
        let starts = [t.words.len(), t.segments.len(), t.silences.len()].map(|n| Some(n as u64));
        if starts != at || t.language != slice.language || t.models != slice.models {
            return Err(out_of_step(&artifact, "items"));
        }
        t.words.extend(slice.words);
        t.segments.extend(slice.segments);
        t.silences.extend(slice.silences);
        let next = match &page["nextCursor"] {
            Value::Null => {
                let mut head = page;
                head.as_object_mut().map(|o| o.remove("transcript"));
                let t = whole.expect("one page read");
                if t.words.len() as u64 != word_count {
                    return Err(out_of_step(&artifact, "wordCount"));
                }
                t.validate(duration_ms).map_err(|e| invalid(&artifact, e))?;
                return Ok(Fetched {
                    artifact: parsed,
                    head,
                    transcript: t,
                });
            }
            n => n.as_u64().filter(|n| *n > cursor),
        };
        cursor = next.ok_or_else(|| out_of_step(&artifact, "nextCursor"))?;
        page = backend.project_call(
            "analysis.get",
            json!({ "ref": artifact, "cursor": cursor, "maxBytes": PAGE_BYTES, "expect": content }),
        )?;
    }
    Err(out_of_step(&artifact, "too many pages"))
}

/// The server's miss by asset, with [`NOT_ANALYZED_FIX`]; anything else as it came.
fn missing(e: CoreError, of: TranscriptOf<'_>) -> CoreError {
    match of {
        TranscriptOf::Asset { .. } if e.code == "ARTIFACT_NOT_FOUND" => {
            e.with_fix(NOT_ANALYZED_FIX)
        }
        _ => e,
    }
}

#[cfg(test)]
#[path = "transcripts_tests.rs"]
mod tests;
