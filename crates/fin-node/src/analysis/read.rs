//! The read side of the analysis cache (plan 8C Task 17, its read half; Decisions 3 and 20):
//! what `analysis.get`, `analysis.marks` and `analysis.status` answer. The caller has already
//! found the entry by reach (`get`/`find`, which touch its last use); these read without touching.
//!
//! - [`Cache::transcript`]: the cached transcript, its bytes checked against the recorded BLAKE3
//!   and parsed **and validated** with fin-core's rules ([`Transcript::from_json`]): an artifact
//!   adopted at open is not content-validated, so the read is where a control or bidi character
//!   is refused (`ANALYSIS_FAILED {stage: read, rule, at, artifact}`; no text of the artifact in
//!   the error). The last one read is kept ([`Memo`]): a builder reads one artifact page by page.
//! - [`page`]: the transcript's items in reading order (each word, the segments starting at it,
//!   the silences up to the next word), from item `cursor` while the reply's JSON stays within
//!   `maxBytes` (at least one item; a long run of silences continues onto later pages), as a
//!   slice of the transcript (`transcript`: its language, models and the page's items). Each
//!   page says where its words, segments and silences start (`firstWord`, `firstSegment`,
//!   `firstSilence`), and the pages joined are the artifact. A page is bounded in bytes, not words.
//! - [`Cache::listing`]: the newest entry of each kind made from some fingerprints, and the
//!   entries serving a project (`served`), untouched: what the project can get.
//!
//! The memo is keyed on the ref and its content hash, so a ref committed again with other
//! bytes is read again; it is dropped on a hash mismatch and at close.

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

/// An entry of [`Cache::listing`]: `served` when it serves the project (gettable by ref),
/// else reached through an asset of its fingerprint (gettable by asset and kind).
#[derive(Serialize)]
pub struct Listed {
    #[serde(flatten)]
    pub entry: Entry,
    pub served: bool,
}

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
            if memo.0.as_ref().is_some_and(|(r, _, _)| *r == id) {
                memo.0 = None;
            }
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

    /// The newest entry of each kind made from any of `fingerprints` (what `find` answers for
    /// an asset of that fingerprint) and every entry serving `project`, untouched: by
    /// fingerprint, then kind, newest first.
    pub fn listing(
        &self,
        fingerprints: &[String],
        project: Option<&str>,
    ) -> Result<Vec<Listed>, CoreError> {
        let (mut made, served) = self.index.listing(fingerprints, project)?;
        let by_age = |a: &Entry, b: &Entry| {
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
        };
        made.sort_by(by_age);
        // The newest of each (fingerprint, kind): the first of its run.
        made.dedup_by(|a, b| a.fingerprint == b.fingerprint && a.kind == b.kind);
        let is_served: std::collections::BTreeSet<String> =
            served.iter().map(|e| e.artifact.to_string()).collect();
        let mut out: Vec<Entry> = made.into_iter().chain(served).collect();
        out.sort_by(by_age);
        out.dedup_by(|a, b| a.artifact == b.artifact);
        Ok(out
            .into_iter()
            .map(|entry| Listed {
                served: is_served.contains(&entry.artifact.to_string()),
                entry,
            })
            .collect())
    }
}

fn len_of(v: &impl Serialize) -> u64 {
    serde_json::to_vec(v).map_or(0, |b| b.len() as u64)
}

/// `INVALID_REQUEST {field: maxBytes}` outside 64 KiB to 768,000: checked before the file is read.
pub fn check_max_bytes(max_bytes: u64) -> Result<(), CoreError> {
    if (PAGE_MIN_BYTES..=PAGE_MAX_BYTES).contains(&max_bytes) {
        Ok(())
    } else {
        Err(invalid(
            "maxBytes",
            "range",
            format!("maxBytes is {PAGE_MIN_BYTES} to {PAGE_MAX_BYTES}"),
        ))
    }
}

/// One item of a transcript in reading order.
#[derive(Clone, Copy)]
enum Item {
    Word(usize),
    Segment(usize),
    Silence(usize),
}

/// The transcript's items in reading order: each word, then the segments starting at it, then
/// the silences up to the next word's start (before the first word: with the first word; with
/// no words: the silences alone).
fn items(t: &Transcript) -> Vec<Item> {
    let n = t.words.len();
    let mut out = Vec::with_capacity(n + t.segments.len() + t.silences.len());
    let (mut s, mut z, mut w) = (0usize, 0usize, 0usize);
    for u in 0..n.max(1) {
        if u < n {
            out.push(Item::Word(u));
        }
        while s < t.segments.len() && (t.segments[s].words[0] as usize) <= u {
            out.push(Item::Segment(s));
            s += 1;
        }
        while z < t.silences.len() {
            while w + 1 < n && t.words[w + 1].start_ms <= t.silences[z].start_ms {
                w += 1;
            }
            if u + 1 < n && w > u {
                break;
            }
            out.push(Item::Silence(z));
            z += 1;
        }
    }
    out.extend((s..t.segments.len()).map(Item::Segment));
    out
}

/// The page of `t` from item `cursor` within `max_bytes` (module docs): the reply's JSON.
pub fn page(
    entry: &Entry,
    t: &Transcript,
    cursor: u64,
    max_bytes: u64,
) -> Result<Value, CoreError> {
    check_max_bytes(max_bytes)?;
    let all = items(t);
    let total = all.len();
    if cursor > total as u64 || (cursor == total as u64 && total > 0) {
        return Err(invalid(
            "cursor",
            "outOfRange",
            format!("cursor {cursor} is past the transcript's {total} items"),
        )
        .with_detail("count", total));
    }
    let first = cursor as usize;
    let (mut w0, mut s0, mut z0) = (0usize, 0usize, 0usize);
    for it in &all[..first] {
        match it {
            Item::Word(_) => w0 += 1,
            Item::Segment(_) => s0 += 1,
            Item::Silence(_) => z0 += 1,
        }
    }
    let mut reply = json!({
        "artifact": entry.artifact.to_string(),
        "kind": entry.kind.as_str(),
        "fingerprint": entry.fingerprint,
        "contentBlake3": entry.content_blake3,
        "bytes": entry.bytes,
        "durationMs": entry.duration_ms,
        "createdAt": entry.created_at,
        "analyzer": entry.recipe.spec.analyzer,
        "analyzerVersion": entry.recipe.spec.analyzer_version,
        "wordCount": t.words.len(),
        "cursor": cursor,
        "nextCursor": u32::MAX,
        "firstWord": w0,
        "firstSegment": s0,
        "firstSilence": z0,
        "transcript": {
            "language": t.language,
            "models": t.models,
            "words": [],
            "segments": [],
            "silences": [],
        },
    });
    let mut used = len_of(&reply);
    let (mut w1, mut s1, mut z1) = (w0, s0, z0);
    let mut end = first;
    for it in &all[first..] {
        let size = 1 + match *it {
            Item::Word(i) => len_of(&t.words[i]),
            Item::Segment(i) => len_of(&t.segments[i]),
            Item::Silence(i) => len_of(&t.silences[i]),
        };
        if end > first && used + size > max_bytes {
            break;
        }
        used += size;
        end += 1;
        match it {
            Item::Word(_) => w1 += 1,
            Item::Segment(_) => s1 += 1,
            Item::Silence(_) => z1 += 1,
        }
    }
    reply["nextCursor"] = if end < total { json!(end) } else { Value::Null };
    reply["transcript"]["words"] = json!(t.words[w0..w1]);
    reply["transcript"]["segments"] = json!(t.segments[s0..s1]);
    reply["transcript"]["silences"] = json!(t.silences[z0..z1]);
    Ok(reply)
}
