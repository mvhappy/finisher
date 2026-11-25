//! The read side of the analysis cache (plan 8C Task 17, its read half; Decisions 3 and 20):
//! what `analysis.get`, `analysis.marks` and `analysis.status` answer. The caller has already
//! found the entry by reach (`get`/`find`, which touch its last use); these read without touching.
//!
//! - [`Cache::transcript`]: the cached transcript, its bytes checked against the recorded BLAKE3
//!   and parsed **and validated** with fin-core's rules ([`Transcript::from_json`]): an artifact
//!   adopted at open is not content-validated, so the read is where a control or bidi character
//!   is refused (`ANALYSIS_FAILED {stage: read, rule, at, artifact}`; no text of the artifact in
//!   the error). The last one read is kept ([`Memo`]): a builder reads one artifact page by page.
//! - [`page`]: the words from `cursor` while the reply's JSON stays within `maxBytes` (at least
//!   one word), each page with the segments that start at its words and the silences from its
//!   first word to the next page's (the first page also those before the first word), so the
//!   pages concatenated are the artifact. A page is bounded in bytes, not words.
//! - [`Cache::listing`]: the entries of some fingerprints, or serving a project, untouched.

// The cache's own files under server data, never a library path.
#![allow(clippy::disallowed_methods)]

use std::io::Read;
use std::sync::Arc;

use fin_core::CoreError;
use fin_core::analysis::{ArtifactRef, MAX_JSON_BYTES, Transcript};
use serde::Serialize;
use serde_json::{Value, json};

use super::index::{Entry, cache_io};
use super::store::{Cache, artifact_file};

/// The least and the most a page may hold (Decision 17's `CallLimits.pageBytes`).
pub const PAGE_MIN_BYTES: u64 = 64 * 1024;
pub const PAGE_MAX_BYTES: u64 = 768_000;

/// The transcript read last: `(ref, contentBlake3, transcript)`.
#[derive(Default)]
pub struct Memo(Option<(String, String, Arc<Transcript>)>);

pub fn not_found(artifact: &str) -> CoreError {
    CoreError::new(
        "ARTIFACT_NOT_FOUND",
        format!("no cached artifact {artifact} for this project"),
    )
    .with_details(json!({ "artifact": artifact }))
    .with_fix("ask for the artifact of an asset of the project (analysis.get with asset and kind), or analyze it again")
}

fn invalid(field: &str, reason: &str, message: impl Into<String>) -> CoreError {
    CoreError::new("INVALID_REQUEST", message)
        .with_details(json!({ "field": field, "reason": reason }))
}

fn failed(artifact: &str, rule: &str, at: Option<&Value>) -> CoreError {
    let mut details = json!({ "stage": "read", "rule": rule, "artifact": artifact });
    if let Some(at) = at {
        details["at"] = at.clone();
    }
    CoreError::new(
        "ANALYSIS_FAILED",
        format!("the cached artifact {artifact} is not a valid transcript ({rule})"),
    )
    .with_details(details)
    .with_fix("analyze the clip again: this server will not serve that artifact")
}

/// `ARTIFACT_STALE {artifact, reason: content, expected, actual}` unless `expect` is the entry's hash.
pub fn check_expect(entry: &Entry, expect: Option<&str>) -> Result<(), CoreError> {
    match expect {
        Some(e) if e != entry.content_blake3 => Err(CoreError::new(
            "ARTIFACT_STALE",
            format!("{} changed since its first page was read", entry.artifact),
        )
        .with_details(
            json!({ "artifact": entry.artifact.to_string(), "reason": "content",
                              "expected": e, "actual": entry.content_blake3 }),
        )
        .with_fix("read it again from its first page (cursor 0, no expect)")),
        _ => Ok(()),
    }
}

impl Cache {
    /// The entry of `artifact`, untouched; `ARTIFACT_NOT_FOUND` when there is none.
    pub fn entry_of(&self, artifact: &str) -> Result<Entry, CoreError> {
        let r = ArtifactRef::parse(artifact).map_err(|_| not_found(artifact))?;
        self.index
            .get(&r.to_string())?
            .ok_or_else(|| not_found(artifact))
    }

    /// The transcript `artifact`, checked (module docs); the entry with it.
    pub fn transcript(
        &self,
        artifact: &str,
        memo: &mut Memo,
    ) -> Result<(Entry, Arc<Transcript>), CoreError> {
        let entry = self.entry_of(artifact)?;
        let id = entry.artifact.to_string();
        if entry.kind.as_str() != "transcript" {
            return Err(
                invalid("kind", "notTranscript", format!("{id} is not a transcript"))
                    .with_detail("kind", entry.kind.as_str().into_owned()),
            );
        }
        if let Some((r, h, t)) = &memo.0
            && *r == id
            && *h == entry.content_blake3
        {
            return Ok((entry, t.clone()));
        }
        let path = artifact_file(&self.root, &entry.artifact);
        let file = match std::fs::File::open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(not_found(&id)),
            Err(e) => return Err(cache_io("io", format!("cannot read {id}: {e}"))),
        };
        let mut bytes = Vec::new();
        file.take(MAX_JSON_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| cache_io("io", format!("cannot read {id}: {e}")))?;
        if blake3::hash(&bytes).to_hex().as_str() != entry.content_blake3 {
            return Err(failed(&id, "contentBlake3", None));
        }
        let t = Transcript::from_json(&bytes, entry.duration_ms).map_err(|e| {
            let rule = e
                .details
                .get("rule")
                .and_then(Value::as_str)
                .unwrap_or("json");
            failed(&id, rule, e.details.get("at"))
        })?;
        let t = Arc::new(t);
        memo.0 = Some((id, entry.content_blake3.clone(), t.clone()));
        Ok((entry, t))
    }

    /// The entries made from any of `fingerprints` or serving `project`, untouched: by
    /// fingerprint, then kind, newest first.
    pub fn listing(
        &self,
        fingerprints: &[String],
        project: Option<&str>,
    ) -> Result<Vec<Entry>, CoreError> {
        let mut out = self.index.listing(fingerprints, project)?;
        out.sort_by(|a, b| {
            (
                &a.fingerprint,
                a.kind.as_str(),
                -a.created_at,
                a.artifact.to_string(),
            )
                .cmp(&(
                    &b.fingerprint,
                    b.kind.as_str(),
                    -b.created_at,
                    b.artifact.to_string(),
                ))
        });
        out.dedup_by(|a, b| a.artifact == b.artifact);
        Ok(out)
    }
}

fn len_of(v: &impl Serialize) -> u64 {
    serde_json::to_vec(v).map_or(0, |b| b.len() as u64)
}

/// The unit of each silence: the last word starting at or before it (0 before the first word).
fn silence_units(t: &Transcript) -> Vec<usize> {
    let mut w = 0usize;
    t.silences
        .iter()
        .map(|s| {
            while w + 1 < t.words.len() && t.words[w + 1].start_ms <= s.start_ms {
                w += 1;
            }
            w
        })
        .collect()
}

/// The page of `t` from word `cursor` within `max_bytes` (module docs): the reply's JSON.
pub fn page(
    entry: &Entry,
    t: &Transcript,
    cursor: u64,
    max_bytes: u64,
) -> Result<Value, CoreError> {
    if !(PAGE_MIN_BYTES..=PAGE_MAX_BYTES).contains(&max_bytes) {
        return Err(invalid(
            "maxBytes",
            "range",
            format!("maxBytes is {PAGE_MIN_BYTES} to {PAGE_MAX_BYTES}"),
        ));
    }
    let n = t.words.len();
    if (n == 0 && cursor != 0) || (n > 0 && cursor >= n as u64) {
        return Err(invalid(
            "cursor",
            "outOfRange",
            format!("cursor {cursor} is past the transcript's {n} words"),
        )
        .with_detail("count", n));
    }
    let first = cursor as usize;
    let mut reply = json!({
        "artifact": entry.artifact.to_string(),
        "kind": entry.kind.as_str(),
        "fingerprint": entry.fingerprint,
        "contentBlake3": entry.content_blake3,
        "bytes": entry.bytes,
        "durationMs": entry.duration_ms,
        "createdAt": entry.created_at,
        "recipe": entry.recipe,
        "language": t.language,
        "models": t.models,
        "wordCount": n,
        "cursor": cursor,
        "next": u32::MAX,
        "words": [],
        "segments": [],
        "silences": [],
    });
    let base = len_of(&reply);
    let units = silence_units(t);
    let seg0 = t
        .segments
        .partition_point(|s| (s.words[0] as usize) < first);
    let sil0 = if first == 0 {
        0
    } else {
        units.partition_point(|&u| u < first)
    };
    let (mut seg, mut sil, mut end, mut used) = (seg0, sil0, first, base);
    loop {
        // One unit: word `end`, the segments starting at it, the silences up to the next word.
        let mut size = if end < n {
            len_of(&t.words[end]) + 1
        } else {
            0
        };
        let mut s = seg;
        while s < t.segments.len() && (t.segments[s].words[0] as usize) <= end {
            size += len_of(&t.segments[s]) + 1;
            s += 1;
        }
        let mut z = sil;
        while z < units.len() && (units[z] <= end || end + 1 >= n) {
            size += len_of(&t.silences[z]) + 1;
            z += 1;
        }
        if end > first && used + size > max_bytes {
            break;
        }
        used += size;
        (seg, sil, end) = (s, z, end + 1);
        if end >= n {
            break;
        }
    }
    let end = end.min(n);
    reply["next"] = if end < n { json!(end) } else { Value::Null };
    reply["words"] = json!(t.words[first..end]);
    reply["segments"] = json!(t.segments[seg0..seg]);
    reply["silences"] = json!(t.silences[sil0..sil]);
    Ok(reply)
}
