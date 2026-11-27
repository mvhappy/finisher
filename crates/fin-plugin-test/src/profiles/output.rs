//! An analyzer run's result and cadence, judged as the host takes them (plan 8C Decisions 13
//! and 14; `analyze.ts`, fin-node's `analyzeResultCheck` and `commitArtifact`).
//!
//! **The result** ([`judge_result`]) must decode as an `AnalyzeResult` whose names are plain and
//! hashes well formed (`schema`), hold exactly one artifact (`artifacts`) of the analyzer's
//! declared kind (`kind`), and name a file the job wrote in `out/`: present (`missing`), not a
//! link (`link`), a regular file (`notRegular`) with one link (`linked`), exactly the declared
//! `bytes` and at most [`MAX_OUTPUT_BYTES`] (`size`), that BLAKE3 (`hash`), and, for a
//! `transcript`, the fin-core type (unknown fields refused) that `Transcript::validate` passes
//! for the input's duration (`schema`; a pack kind's `artifactSchema` is not checked here).
//! Each failure is `PLUGIN_OUTPUT_INVALID {reason, file?}`. A file in `out/` the result does not
//! list is ignored, as the host ignores it.
//!
//! **The cadence** ([`longest_gap`]): the kind promises a `progress` message at least every
//! 10 s ([`MAX_GAP_MS`]); the longest stretch without one, from the start to the end, is the
//! measure. A run that ends before the first report is due needs none.

use std::path::Path;

use fin_core::analysis::{ArtifactKind, Transcript};
use fin_plugin_api::protocol::AnalyzeResult;
use serde_json::{Value, json};

/// The longest a run may go without a `progress` message (Decision 13).
pub const MAX_GAP_MS: u64 = 10_000;
/// The largest artifact the host copies (`commitArtifact`'s cap, Decision 14).
pub const MAX_OUTPUT_BYTES: u64 = 64 << 20;

/// Why the host refuses a result: `(reason, message, details)`.
pub type Refusal = (&'static str, String, Value);

fn refuse(reason: &'static str, file: Option<&str>, message: String) -> Refusal {
    let mut details = json!({ "reason": reason });
    if let Some(f) = file {
        details["file"] = json!(f);
    }
    (reason, message, details)
}

/// `value` as the host takes it from an analyzer of `kind` whose job's `out/` is `out`, over an
/// input of `duration_ms`.
pub fn judge_result(
    value: &Value,
    kind: &ArtifactKind,
    out: &Path,
    duration_ms: u64,
) -> Result<AnalyzeResult, Refusal> {
    let result: AnalyzeResult = serde_json::from_value(value.clone()).map_err(|e| {
        refuse(
            "schema",
            None,
            format!("the answer is not an analyze result: {e}"),
        )
    })?;
    result
        .check()
        .map_err(|why| refuse("schema", None, format!("the analyze result: {why}")))?;
    let [a] = result.artifacts.as_slice() else {
        let n = result.artifacts.len();
        let mut r = refuse("artifacts", None, format!("{n} artifacts, not exactly one"));
        r.2["count"] = json!(n);
        return Err(r);
    };
    let file = Some(a.file.as_str());
    if &a.kind != kind {
        return Err(refuse(
            "kind",
            file,
            format!(
                "an artifact of kind {}, the analyzer declares {}",
                a.kind.as_str(),
                kind.as_str()
            ),
        ));
    }
    let path = out.join(&a.file);
    let Ok(meta) = std::fs::symlink_metadata(&path) else {
        return Err(refuse(
            "missing",
            file,
            format!("the result names {}, which out/ does not hold", a.file),
        ));
    };
    if meta.file_type().is_symlink() {
        return Err(refuse("link", file, format!("out/{} is a link", a.file)));
    }
    if !meta.is_file() {
        return Err(refuse(
            "notRegular",
            file,
            format!("out/{} is not a regular file", a.file),
        ));
    }
    #[cfg(unix)]
    if std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
        return Err(refuse(
            "linked",
            file,
            format!("out/{} has another link", a.file),
        ));
    }
    if meta.len() != a.bytes || a.bytes > MAX_OUTPUT_BYTES {
        let mut r = refuse(
            "size",
            file,
            format!(
                "out/{} holds {} bytes, the result declares {}",
                a.file,
                meta.len(),
                a.bytes
            ),
        );
        r.2["bytes"] = json!(meta.len());
        r.2["declared"] = json!(a.bytes);
        r.2["max"] = json!(MAX_OUTPUT_BYTES);
        return Err(r);
    }
    let bytes =
        std::fs::read(&path).map_err(|e| refuse("io", file, format!("out/{}: {e}", a.file)))?;
    if blake3::hash(&bytes).to_hex().as_str() != a.content_blake3 {
        return Err(refuse(
            "hash",
            file,
            format!("out/{}'s BLAKE3 is not the declared one", a.file),
        ));
    }
    if kind.as_str() == "transcript" {
        let checked = serde_json::from_slice::<Transcript>(&bytes)
            .map_err(|e| e.to_string())
            .and_then(|t| t.validate(duration_ms).map_err(|e| e.message));
        if let Err(why) = checked {
            return Err(refuse(
                "schema",
                file,
                format!("out/{} is not a valid transcript: {why}", a.file),
            ));
        }
    }
    Ok(result)
}

/// The longest stretch, in ms, between the run's start (0), each report (ms from the start, in
/// order) and its end.
pub fn longest_gap(reports_ms: &[u64], end_ms: u64) -> u64 {
    let mut last = 0;
    let mut gap = 0;
    for &t in reports_ms.iter().chain([end_ms].iter()) {
        gap = gap.max(t.saturating_sub(last));
        last = last.max(t);
    }
    gap
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(k: &str) -> ArtifactKind {
        serde_json::from_value(json!(k)).unwrap()
    }

    const TRANSCRIPT: &str = r#"{"language":"en","models":{"asr":"echo","aligner":"none","corrector":"none"},"words":[{"text":"echo","startMs":0,"endMs":900,"conf":1.0,"timing":"asr","filler":false}],"segments":[{"startMs":0,"endMs":900,"words":[0,1]}],"silences":[]}"#;

    /// The result that names `bytes` as `artifact.json`, truly.
    fn result_of(bytes: &[u8]) -> Value {
        json!({ "artifacts": [{
            "kind": "transcript", "file": "artifact.json", "bytes": bytes.len(),
            "contentBlake3": blake3::hash(bytes).to_hex().as_str()
        }] })
    }

    /// `out/` holding a valid `artifact.json`, and the result that names it truly.
    fn setup() -> (tempfile::TempDir, Value) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("artifact.json"), TRANSCRIPT).unwrap();
        (dir, result_of(TRANSCRIPT.as_bytes()))
    }

    fn reason(v: &Value, out: &Path) -> &'static str {
        judge_result(v, &kind("transcript"), out, 1_000)
            .unwrap_err()
            .0
    }

    #[test]
    fn a_true_result_passes() {
        let (dir, v) = setup();
        judge_result(&v, &kind("transcript"), dir.path(), 1_000).unwrap();
        // A file the result does not list is ignored, as the host ignores it.
        std::fs::write(dir.path().join("scratch.bin"), b"x").unwrap();
        judge_result(&v, &kind("transcript"), dir.path(), 1_000).unwrap();
    }

    #[test]
    fn each_refusal_has_its_reason() {
        let (dir, v) = setup();
        let out = dir.path();
        let with = |f: &dyn Fn(&mut Value)| {
            let mut v = v.clone();
            f(&mut v);
            v
        };
        assert_eq!(reason(&json!({ "artifacts": 1 }), out), "schema");
        let bad_name = with(&|v| v["artifacts"][0]["file"] = json!("../artifact.json"));
        assert_eq!(reason(&bad_name, out), "schema");
        let two = with(&|v| {
            let a = v["artifacts"][0].clone();
            v["artifacts"].as_array_mut().unwrap().push(a);
        });
        assert_eq!(reason(&two, out), "artifacts");
        assert_eq!(reason(&json!({ "artifacts": [] }), out), "artifacts");
        let other_kind = with(&|v| v["artifacts"][0]["kind"] = json!("scenes"));
        assert_eq!(reason(&other_kind, out), "kind");
        let unwritten = with(&|v| v["artifacts"][0]["file"] = json!("never.json"));
        assert_eq!(reason(&unwritten, out), "missing");
        // Not a transcript, or one past the input's end, with a true size and hash.
        let garbage = br#"{"garbage":1}"#;
        std::fs::write(out.join("artifact.json"), garbage).unwrap();
        assert_eq!(reason(&result_of(garbage), out), "schema");
        std::fs::write(out.join("artifact.json"), TRANSCRIPT).unwrap();
        let short = judge_result(&v, &kind("transcript"), out, 500).unwrap_err();
        assert_eq!(short.0, "schema");
        let size = with(&|v| v["artifacts"][0]["bytes"] = json!(3));
        assert_eq!(reason(&size, out), "size");
        let hash = with(&|v| v["artifacts"][0]["contentBlake3"] = json!("0".repeat(64)));
        assert_eq!(reason(&hash, out), "hash");
        std::fs::create_dir(out.join("dir.json")).unwrap();
        let dir_file = with(&|v| v["artifacts"][0]["file"] = json!("dir.json"));
        assert_eq!(reason(&dir_file, out), "notRegular");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(out.join("artifact.json"), out.join("link.json")).unwrap();
            let link = with(&|v| v["artifacts"][0]["file"] = json!("link.json"));
            assert_eq!(reason(&link, out), "link");
            std::fs::hard_link(out.join("artifact.json"), out.join("hard.json")).unwrap();
            assert_eq!(reason(&v, out), "linked");
            std::fs::remove_file(out.join("hard.json")).unwrap();
        }
        // Over the host's 64 MiB cap, though true.
        let big = vec![b' '; (MAX_OUTPUT_BYTES + 1) as usize];
        std::fs::write(out.join("artifact.json"), &big).unwrap();
        assert_eq!(reason(&result_of(&big), out), "size");
    }

    #[test]
    fn the_longest_gap_spans_start_reports_and_end() {
        assert_eq!(longest_gap(&[], 300), 300);
        assert_eq!(longest_gap(&[4_000, 9_000], 12_000), 5_000);
        assert_eq!(longest_gap(&[11_000], 12_000), 11_000);
        assert_eq!(longest_gap(&[2_000, 2_000, 14_500], 15_000), 12_500);
        assert!(longest_gap(&[9_000, 18_000], 26_000) <= MAX_GAP_MS);
    }
}
