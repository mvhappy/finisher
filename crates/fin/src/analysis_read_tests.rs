//! `analysis_read.rs`'s unit tests (plan 7G Task 5, 8C Task 17's read half): a transcript is read
//! page by page and joined (later pages sent with the first page's hash as `expect`), checked
//! with 8C's rules; the server's refusals come back unchanged.

use std::cell::RefCell;
use std::path::Path;

use fin_core::analysis::{Segment, TWord, TranscriptModels, WordTiming};
use fin_core::{CommittedTx, CoreError, Rational, Tx};

use fin_core::analysis::Transcript;
use serde_json::{Value, json};

use super::*;
use crate::backend::{CommitOpts, Probed, Snapshot, TxLookup};

/// A server answering `analysis.get` with `pages` by cursor (the cursor is the page's index),
/// or with `refuse`; it records every payload.
struct Pages {
    pages: Vec<Value>,
    refuse: Option<CoreError>,
    asked: RefCell<Vec<Value>>,
}

impl Backend for Pages {
    fn snapshot(&self, _branch: &str) -> Result<Snapshot, CoreError> {
        unreachable!()
    }
    fn commit(&self, _: &Tx, _: Option<&Value>, _: &CommitOpts) -> Result<CommittedTx, CoreError> {
        unreachable!()
    }
    fn tx_get(&self, _tx_id: &str) -> Result<TxLookup, CoreError> {
        unreachable!()
    }
    fn project_call(&self, tag: &str, payload: Value) -> Result<Value, CoreError> {
        assert_eq!(tag, "analysis.get");
        self.asked.borrow_mut().push(payload.clone());
        if let Some(e) = &self.refuse {
            return Err(e.clone());
        }
        let cursor = payload["cursor"].as_u64().unwrap() as usize;
        Ok(self.pages[cursor].clone())
    }
    fn rebuild(&self) -> Result<(Value, bool), CoreError> {
        unreachable!()
    }
    fn probe(&self, _path: &Path) -> Result<Probed, CoreError> {
        unreachable!()
    }
    fn create_project(
        &self,
        _: &Path,
        _: &str,
        _: Rational,
        _: Option<&str>,
    ) -> Result<Value, CoreError> {
        unreachable!()
    }
    fn open_project(&self, _dir: &Path, _relocate: bool) -> Result<Value, CoreError> {
        unreachable!()
    }
}

fn word(text: &str, start_ms: u64, end_ms: u64) -> TWord {
    TWord {
        text: text.into(),
        spoken: None,
        start_ms,
        end_ms,
        conf: 0.9,
        timing: WordTiming::Aligned,
        speaker: None,
        filler: false,
    }
}

fn whole() -> Transcript {
    Transcript {
        language: "en".into(),
        models: TranscriptModels {
            asr: "parakeet".into(),
            aligner: "wav2vec2".into(),
            corrector: "boundary-start".into(),
        },
        words: vec![
            word("one", 0, 200),
            word("two", 300, 500),
            word("three", 600, 800),
            word("four", 900, 1100),
        ],
        segments: vec![Segment {
            start_ms: 0,
            end_ms: 1100,
            words: [0, 4],
        }],
        silences: Vec::new(),
    }
}

/// `t` as two pages (words 0–1 with the segment, then words 2–3), as fin-node's `page` cuts it.
fn two_pages(t: &Transcript) -> Vec<Value> {
    let page = |cursor: u64, next: Value, first_word: usize, words: &[TWord], segs: &[Segment]| {
        json!({
            "artifact": "ar:transcript:0123456789abcdef", "kind": "transcript",
            "fingerprint": "fp2:x", "contentBlake3": "h1", "bytes": 10, "durationMs": 2000,
            "createdAt": 1, "analyzer": "transcribe", "analyzerVersion": "1", "wordCount": 4,
            "cursor": cursor, "nextCursor": next, "firstWord": first_word,
            "firstSegment": if first_word == 0 { 0 } else { 1 }, "firstSilence": 0,
            "transcript": { "language": t.language, "models": t.models, "words": words,
                            "segments": segs, "silences": [] },
        })
    };
    vec![
        page(0, json!(1), 0, &t.words[..2], &t.segments),
        page(1, Value::Null, 2, &t.words[2..], &[]),
    ]
}

fn pages(pages: Vec<Value>) -> Pages {
    Pages {
        pages,
        refuse: None,
        asked: RefCell::new(Vec::new()),
    }
}

#[test]
fn pages_join_into_the_transcript() {
    let t = whole();
    let b = pages(two_pages(&t));
    assert_eq!(transcript(&b, "main", "a1").unwrap().transcript, t);
    let asked = b.asked.borrow();
    assert_eq!(asked.len(), 2);
    assert_eq!(
        asked[0],
        json!({ "asset": "a1", "kind": "transcript", "branch": "main", "cursor": 0 })
    );
    assert_eq!(asked[1]["cursor"], 1);
    assert_eq!(asked[1]["expect"], "h1", "later pages expect the first's content");
}

#[test]
fn a_page_that_does_not_follow_is_internal() {
    let t = whole();
    for (key, value) in [
        ("firstWord", json!(3)),
        ("firstSegment", json!(0)),
        ("artifact", json!("ar:transcript:ffffffffffffffff")),
        ("nextCursor", json!(1)),
    ] {
        let mut p = two_pages(&t);
        p[1][key] = value;
        let e = transcript(&pages(p), "main", "a1").unwrap_err();
        assert_eq!(e.code, "INTERNAL", "{key}: {e:?}");
    }
    let mut p = two_pages(&t);
    p[0]["wordCount"] = json!(5);
    let e = transcript(&pages(p), "main", "a1").unwrap_err();
    assert_eq!(e.code, "INTERNAL", "{e:?}");
}

#[test]
fn a_joined_transcript_is_checked_by_8c_rules() {
    let mut t = whole();
    t.words[2].start_ms = 400; // overlaps "two"
    let e = transcript(&pages(two_pages(&t)), "main", "a1").unwrap_err();
    assert_eq!(e.code, "ANALYSIS_FAILED", "{e:?}");
    assert_eq!(e.details["stage"], "read");
    assert_eq!(e.details["rule"], "wordOrder");
    assert_eq!(e.details["artifact"], "ar:transcript:0123456789abcdef");
}

#[test]
fn the_read_carries_the_artifact() {
    let t = whole();
    let r = transcript(&pages(two_pages(&t)), "main", "a1").unwrap();
    assert_eq!(r.artifact, "ar:transcript:0123456789abcdef");
    assert_eq!((r.content_blake3.as_str(), r.duration_ms), ("h1", 2000));
}

/// No transcript, or any other refusal: the server's error as it is (a caller adds its fix).
#[test]
fn a_refusal_comes_back_unchanged() {
    for refused in [
        CoreError::new("ARTIFACT_NOT_FOUND", "no transcript of asset a1 is cached")
            .with_details(json!({ "asset": "a1", "kind": "transcript" }))
            .with_fix("analyze the asset first"),
        CoreError::new("SERVER_UNAVAILABLE", "down"),
    ] {
        let b = Pages {
            refuse: Some(refused.clone()),
            ..pages(Vec::new())
        };
        let e = transcript(&b, "main", "a1").unwrap_err();
        assert_eq!((e.code, e.details, e.fix), (refused.code, refused.details, refused.fix));
    }
}
