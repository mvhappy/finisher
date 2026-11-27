use std::cell::RefCell;
use std::path::Path;

use fin_core::analysis::{Segment, Span, TWord, Transcript, TranscriptModels, WordTiming};
use fin_core::{CommittedTx, CoreError, Rational, Tx};
use serde_json::{Value, json};

use super::*;
use crate::backend::{Probed, Snapshot, TxLookup};

const ART: &str = "ar:transcript:0123456789abcdef";

pub(crate) fn word(text: &str, start_ms: u64, end_ms: u64) -> TWord {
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

pub(crate) fn three() -> Transcript {
    Transcript {
        language: "en".into(),
        models: TranscriptModels {
            asr: "parakeet".into(),
            aligner: "wav2vec2".into(),
            corrector: "boundary-start".into(),
        },
        words: vec![
            word("one", 0, 400),
            word("two", 500, 900),
            word("three", 1000, 1400),
        ],
        segments: vec![Segment {
            start_ms: 0,
            end_ms: 1400,
            words: [0, 3],
        }],
        silences: vec![
            Span {
                start_ms: 400,
                end_ms: 500,
            },
            Span {
                start_ms: 900,
                end_ms: 1000,
            },
        ],
    }
}

/// Page `k` of `t` as the server cuts one word per page: word `k`, the segments starting at it
/// and the silences up to the next word.
fn page_of(t: &Transcript, k: usize) -> Value {
    let segs: Vec<&Segment> = t
        .segments
        .iter()
        .filter(|s| s.words[0] as usize == k)
        .collect();
    let first_segment = t
        .segments
        .iter()
        .filter(|s| (s.words[0] as usize) < k)
        .count();
    let next_start = t.words.get(k + 1).map_or(u64::MAX, |w| w.start_ms);
    let first_silence = if k == 0 {
        0
    } else {
        t.silences
            .iter()
            .filter(|z| z.start_ms < t.words[k].start_ms)
            .count()
    };
    let sil: Vec<&Span> = t
        .silences
        .iter()
        .skip(first_silence)
        .filter(|z| z.start_ms < next_start)
        .collect();
    json!({
        "artifact": ART, "kind": "transcript", "fingerprint": "fp", "contentBlake3": "h1",
        "bytes": 10, "durationMs": 10_000, "createdAt": 1, "analyzer": "transcribe",
        "analyzerVersion": "1.0.0", "wordCount": t.words.len(), "cursor": k as u64 * 10,
        "nextCursor": if k + 1 < t.words.len() { json!((k as u64 + 1) * 10) } else { Value::Null },
        "firstWord": k, "firstSegment": first_segment, "firstSilence": first_silence,
        "transcript": { "language": t.language, "models": t.models, "words": [t.words[k]],
                        "segments": segs, "silences": sil },
    })
}

type Answer = Box<dyn Fn(&Value) -> Result<Value, CoreError>>;

/// A fake answering `analysis.get` page by page through `pages`, recording each payload.
struct Pages {
    pages: Answer,
    asked: RefCell<Vec<Value>>,
}

impl Pages {
    fn of(t: Transcript) -> Pages {
        Pages::with(move |p| {
            Ok(page_of(
                &t,
                (p["cursor"].as_u64().unwrap_or(0) / 10) as usize,
            ))
        })
    }
    fn with(f: impl Fn(&Value) -> Result<Value, CoreError> + 'static) -> Pages {
        Pages {
            pages: Box::new(f),
            asked: RefCell::default(),
        }
    }
}

impl Backend for Pages {
    fn snapshot(&self, _: &str) -> Result<Snapshot, CoreError> {
        unreachable!()
    }
    fn commit(
        &self,
        _: &Tx,
        _: Option<&Value>,
        _: &crate::backend::CommitOpts,
    ) -> Result<CommittedTx, CoreError> {
        unreachable!()
    }
    fn tx_get(&self, _: &str) -> Result<TxLookup, CoreError> {
        unreachable!()
    }
    fn project_call(&self, tag: &str, payload: Value) -> Result<Value, CoreError> {
        assert_eq!(tag, "analysis.get", "fin only reads");
        self.asked.borrow_mut().push(payload.clone());
        (self.pages)(&payload)
    }
    fn rebuild(&self) -> Result<(Value, bool), CoreError> {
        unreachable!()
    }
    fn probe(&self, _: &Path) -> Result<Probed, CoreError> {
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
    fn open_project(&self, _: &Path, _: bool) -> Result<Value, CoreError> {
        unreachable!()
    }
}

const A1: TranscriptOf<'static> = TranscriptOf::Asset {
    asset: "a1",
    branch: "main",
};

#[test]
fn pages_join_into_the_transcript() {
    let b = Pages::of(three());
    let got = fetch(&b, A1).unwrap();
    assert_eq!(got.transcript, three());
    assert_eq!(got.artifact.to_string(), ART);
    assert!(got.head.get("transcript").is_none());
    assert_eq!(got.head["analyzer"], "transcribe");
    let asked = b.asked.borrow();
    assert_eq!(asked.len(), 3);
    assert_eq!(
        asked[0],
        json!({ "asset": "a1", "kind": "transcript", "branch": "main", "maxBytes": PAGE_BYTES })
    );
    // Later pages by the ref the first answered, pinned to its content.
    assert_eq!(
        asked[2],
        json!({ "ref": ART, "cursor": 20, "maxBytes": PAGE_BYTES, "expect": "h1" })
    );
}

#[test]
fn a_page_out_of_step_is_refused() {
    let t = three();
    let b = Pages::with(move |p| {
        let mut page = page_of(&t, (p["cursor"].as_u64().unwrap_or(0) / 10) as usize);
        if page["cursor"] == 10 {
            page["firstWord"] = json!(2);
        }
        Ok(page)
    });
    let e = fetch(&b, A1).unwrap_err();
    assert_eq!(e.code, "ANALYSIS_FAILED");
    assert_eq!(e.details["rule"], "page");
    assert_eq!(e.details["artifact"], ART);
}

#[test]
fn a_cursor_that_does_not_advance_is_refused() {
    let t = three();
    let b = Pages::with(move |_| {
        let mut page = page_of(&t, 0);
        page["nextCursor"] = json!(0);
        Ok(page)
    });
    let e = fetch(&b, A1).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["rule"]),
        ("ANALYSIS_FAILED", &json!("page"))
    );
}

/// Gitea #684 decision 8: an adopted artifact is not validated by the host, so `fin` validates
/// what it reads; the error holds no text of the artifact.
#[test]
fn a_bidi_word_fails_the_read_without_its_text() {
    let mut t = three();
    t.words[1].text = "tw\u{202E}o".into();
    let e = fetch(&Pages::of(t), A1).unwrap_err();
    assert_eq!(e.code, "ANALYSIS_FAILED");
    assert_eq!(
        e.details,
        json!({ "stage": "read", "rule": "wordCharacter", "at": "/words/1", "artifact": ART })
    );
    assert!(!e.message.contains("tw"), "{}", e.message);
}

#[test]
fn the_whole_transcript_is_validated_across_pages() {
    // Each page alone is fine; words overlap across the page boundary.
    let mut t = three();
    t.words[1].start_ms = 300;
    t.silences.remove(0);
    let e = fetch(&Pages::of(t), A1).unwrap_err();
    assert_eq!(e.code, "ANALYSIS_FAILED");
    assert_eq!(e.details["rule"], "wordOrder");
}

#[test]
fn a_segment_past_the_words_is_refused() {
    let mut t = three();
    t.segments[0].words = [0, 4];
    let e = fetch(&Pages::of(t), A1).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["rule"]),
        ("ANALYSIS_FAILED", &json!("segment"))
    );
}

/// No cached transcript: the server's miss, with the fix that nothing makes one here.
#[test]
fn a_missing_transcript_says_no_analyzer_is_enabled() {
    let b = Pages::with(|_| {
        Err(CoreError::new("ARTIFACT_NOT_FOUND", "none")
            .with_details(json!({ "asset": "a1", "kind": "transcript" }))
            .with_fix("server fix"))
    });
    let e = fetch(&b, A1).unwrap_err();
    assert_eq!(e.code, "ARTIFACT_NOT_FOUND");
    assert_eq!(e.details, json!({ "asset": "a1", "kind": "transcript" }));
    assert_eq!(e.fix.as_deref(), Some(NOT_ANALYZED_FIX));
    assert_eq!(b.asked.borrow().len(), 1, "one read, nothing started");
}
