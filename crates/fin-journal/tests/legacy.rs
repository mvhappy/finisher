//! Read-only kind versions (`fin_core::events::LEGACY_KINDS`, #645): a stored `log.commit` v2
//! line, a v3 payload without the intent's `seenRev` and `stack`, is read, exported and
//! redacted as it stands, from the content-path cache; a sender may not record one.

mod support;

use fin_core::events::{Purposes, Source, kind, paths_cached};
use fin_journal::{Filter, Journal, JournalOptions};
use serde_json::{Value, json};
use support::*;

/// Options that close a file after a few entries.
fn small(c: &std::sync::Arc<fin_journal::ManualClock>) -> JournalOptions {
    JournalOptions {
        max_file_bytes: 1500,
        ..opts(c)
    }
}

/// A journal whose first file holds one `log.commit` with an intent, rewritten as v2 wrote it,
/// and is closed.
fn with_v2_line(dir: &tempfile::TempDir) -> (Journal, Value) {
    let c = clock();
    let j = Journal::open(&events(dir), training(), small(&c));
    j.record(Source::FinNode, None, commit_with_intent(2));
    j.close();
    let file = files(&events(dir)).pop().unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    let mut line: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(line["kv"], json!(3));
    line["kv"] = json!(2);
    assert!(line["payload"]["intent"][0].get("seenRev").is_none());
    std::fs::write(&file, format!("{line}\n")).unwrap();
    let j = Journal::open(&events(dir), training(), small(&c));
    // A new file: the planted one is closed, so the upload view reads it too.
    c.advance(DAY);
    j.record(Source::FinNode, None, commit(7));
    j.flush().unwrap();
    (j, line)
}

#[test]
fn stored_v2_line_is_read_exported_and_redacted() {
    let dir = tempfile::tempdir().unwrap();
    let (j, line) = with_v2_line(&dir);
    assert!(paths_cached(kind("log.commit", 2).unwrap()));
    let f = Filter::default();
    let mut it = j.read(&f);
    let read: Vec<_> = it.by_ref().collect();
    assert_eq!((it.skipped(), it.unknown()), (0, 0));
    assert_eq!((read[0].kind.as_str(), read[0].kv), ("log.commit", 2));
    assert_eq!(read[0].payload, line["payload"]);
    // The stored view keeps it as written; the training view too.
    let stored: Vec<_> = j.export(&f, None).collect();
    assert_eq!(stored[0].payload, line["payload"]);
    let up: Vec<_> = j.export(&f, Some(Purposes::TRAINING)).collect();
    assert_eq!(up[0].payload["intent"], line["payload"]["intent"]);
    // The diagnostics view redacts it by its content paths (v3's).
    let up: Vec<_> = j.export(&f, Some(Purposes::DIAGNOSTICS)).collect();
    assert_eq!(up[0].kv, 2);
    assert!(up[0].payload.get("intent").is_none(), "{:?}", up[0]);
    assert_eq!(up[0].payload["micros"], line["payload"]["micros"]);
}

#[test]
fn a_sender_may_not_record_log_commit_v2() {
    let dir = tempfile::tempdir().unwrap();
    let c = clock();
    let j = Journal::open(&events(&dir), diagnostics(), opts(&c));
    let session = "01JC00000000000000000000FF";
    let payload = json!({ "record": "edit", "outcome": "accepted", "micros": 3 });
    let e = j
        .record_value(
            Source::FinNode,
            session,
            "log.commit",
            2,
            None,
            payload.clone(),
        )
        .unwrap_err();
    assert_eq!(e.code, "EVENT_KIND_UNKNOWN", "{e:?}");
    j.record_value(Source::FinNode, session, "log.commit", 3, None, payload)
        .unwrap();
    j.flush().unwrap();
    let kvs: Vec<u16> = read_all(&j).iter().map(|e| e.kv).collect();
    assert_eq!(kvs, [3]);
}
