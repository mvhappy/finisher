//! A merged caption has no source (owner decision 2026-11-27, #728): `caption.merge` drops it,
//! its undo puts both sources back and its redo drops it again; a resync skips a caption with
//! no source (`reason: "noSource"`). A merge stored before schema 13 kept one side's source:
//! the record step marks it with the internal `keepSource`, which a client may not send but
//! replay, internal applies and the re-run of a stored older edit accept.

use crate::common;
use crate::transcript_support;

use common::memlog::MemLog;
use common::*;
use fin_core::compose::{caption_resync, captions_from_transcript};
use fin_core::history::LogView;
use fin_core::{ApplyMode, CaptionMerge, CaptionSource, MemIds, Op, Project, apply_tx_mode};
use serde_json::json;
use transcript_support::*;

/// "Hello world", then after a pause "again": cap1 cites words [0, 2), cap2 [2, 3) of 'a'.
fn with_captions() -> Project {
    let p = one_clip();
    let t = transcript(vec![
        word("Hello", 100, 500),
        word("world", 600, 900),
        word("again", 2000, 2300),
    ]);
    let c = captions_from_transcript(&p, "c1", &t, &art('a'), None, "t3", "st1").unwrap();
    apply(&p, c.ops).project
}

fn merge(keep_source: bool) -> Op {
    CaptionMerge {
        item: "cap1".into(),
        with: "cap2".into(),
        keep_source,
    }
    .into()
}

fn source(first: u32, end: u32) -> Option<CaptionSource> {
    Some(CaptionSource {
        artifact: art('a').to_string(),
        word_range: [first, end],
    })
}

fn texts(p: &Project, id: &str) -> Vec<String> {
    block(p, id).words.iter().map(|w| w.text.clone()).collect()
}

#[test]
fn a_merge_drops_the_source() {
    let p = with_captions();
    assert_eq!(block(&p, "cap1").source, source(0, 2));
    let a = apply(&p, vec![merge(false)]);
    assert_eq!(texts(&a.project, "cap1"), ["Hello", "world", "again"]);
    assert_eq!(block(&a.project, "cap1").source, None);
    // The wire shape carries no `keepSource` when false.
    let v = serde_json::to_value(merge(false)).unwrap();
    assert_eq!(
        v,
        json!({"op": "caption.merge", "item": "cap1", "with": "cap2"})
    );
    // Its inverse puts both captions back with their sources.
    let back = undo(&a);
    assert_eq!(block(&back, "cap1"), block(&p, "cap1"));
    assert_eq!(block(&back, "cap2"), block(&p, "cap2"));
}

#[test]
fn undo_and_redo_of_a_merge_keep_its_meaning() {
    let mut log = MemLog::new(with_captions());
    log.commit("main", "m1", "alice", vec![merge(false)]);
    assert_eq!(block(&log.state("main"), "cap1").source, None);
    log.undo("main", "alice", "u1").unwrap();
    assert_eq!(log.state("main"), with_captions());
    log.redo("main", "alice", "r1").unwrap();
    let s = log.state("main");
    assert_eq!(texts(&s, "cap1"), ["Hello", "world", "again"]);
    assert_eq!(block(&s, "cap1").source, None);
    // Replay of the log builds the same state.
    let mut r = with_captions();
    for rec in log.records("main", 0, log.head_seq("main")).unwrap() {
        let c = rec.committed().unwrap();
        r = fin_core::apply_committed(&r, &c.tx, &c.bindings)
            .unwrap()
            .project;
    }
    assert_eq!(r, s);
}

/// `keepSource` is the shape of a merge stored before schema 13: a client may not send it.
#[test]
fn a_client_may_not_send_keep_source() {
    let p = with_captions();
    let e = try_apply(&p, vec![merge(true)]).unwrap_err();
    assert_eq!(e.code, "INVALID_OP");
    assert_eq!(
        e.details,
        json!({"op": "caption.merge", "field": "keepSource", "opIndex": 0})
    );
}

/// Replay, internal applies and the re-run of a stored older edit (a merge or pick copy of
/// it) merge as such a merge did: one range over both sources of one transcript.
#[test]
fn a_stored_merge_keeps_its_source() {
    let p = with_captions();
    for mode in [
        ApplyMode::Replay,
        ApplyMode::Internal,
        ApplyMode::ClientSchema8,
    ] {
        let a = apply_tx_mode(&p, &tx(vec![merge(true)]), &mut MemIds::after(&p), mode)
            .unwrap_or_else(|e| panic!("{mode:?}: {e:?}"));
        assert_eq!(block(&a.project, "cap1").source, source(0, 3), "{mode:?}");
        assert_eq!(
            serde_json::to_value(&a.inverse[0]).unwrap()["source"],
            json!({"artifact": art('a').to_string(), "wordRange": [0, 2]}),
            "{mode:?}"
        );
    }
}

#[test]
fn resync_skips_a_merged_caption() {
    let p = apply(&with_captions(), vec![merge(false)]).project;
    let t = transcript(vec![
        word("Hello", 100, 500),
        word("world", 600, 900),
        word("again", 2000, 2300),
    ]);
    let c = caption_resync(&p, "cap1", &t, &art('a'), None).unwrap();
    assert!(c.ops.is_empty());
    assert_eq!(
        c.echo,
        json!({"item": "cap1", "outcome": "noop", "reason": "noSource"})
    );
}

/// `rec` (a merge edit written now) as a schema-12 writer stored it, read back: its merges lose
/// `keepSource` and the record is stamped 12, so the read's step writes `keepSource: true`.
fn stored_at_12(rec: &fin_core::Record) -> fin_core::Record {
    let mut v = serde_json::to_value(rec).unwrap();
    for at in ["/intent/ops", "/resolved", "/inverse"] {
        for op in v.pointer_mut(at).unwrap().as_array_mut().unwrap() {
            op.as_object_mut().unwrap().remove("keepSource");
        }
    }
    v["schemaVersion"] = json!(12);
    v["intent"]["schemaVersion"] = json!(12);
    fin_core::upcast_record(v).unwrap()
}

/// A log whose `br` (forked from `main` at the captions) holds a merge edit `tx-m` stored at
/// schema 12.
fn log_with_v12_merge() -> MemLog {
    let mut scratch = MemLog::new(with_captions());
    let rec = scratch.append_link(
        "main",
        "tx-m",
        "ann",
        fin_core::Link::Edit,
        vec![merge(false)],
    );
    let record = stored_at_12(&rec.record);
    assert_eq!(
        serde_json::to_value(&record.intent.ops).unwrap(),
        json!([{"op": "caption.merge", "item": "cap1", "with": "cap2", "keepSource": true}])
    );
    let mut log = MemLog::new(with_captions());
    log.fork("br", "main", 0);
    log.import("br", record);
    log
}

/// A merge stored at schema 12 replays to what it replayed to before: one source over both.
#[test]
fn an_old_merge_replays_unchanged() {
    let log = log_with_v12_merge();
    let rec = &log.records("br", 0, 1).unwrap()[0];
    let c = rec.committed().unwrap();
    let replayed = fin_core::apply_committed(&with_captions(), &c.tx, &c.bindings)
        .unwrap()
        .project;
    assert_eq!(block(&replayed, "cap1").source, source(0, 3));
    assert_eq!(replayed, log.state("br"));
    // Its undo puts both sources back, its redo keeps the one source again.
    let mut log = log;
    log.undo("br", "ann", "u1").unwrap();
    assert_eq!(log.state("br"), with_captions());
    log.redo("br", "ann", "r1").unwrap();
    assert_eq!(block(&log.state("br"), "cap1").source, source(0, 3));
}

/// A merge or pick copy of a merge stored at 12 keeps the source as its original does (the
/// re-run of a stored older edit accepts `keepSource`), and so does a copy of that copy (judged
/// by its root); a fresh merge on the target drops it.
#[test]
fn a_copy_of_an_old_merge_keeps_its_source() {
    let mut log = log_with_v12_merge();
    log.merge("br", "main", "ann", "g1", false).unwrap();
    assert_eq!(block(&log.state("main"), "cap1").source, source(0, 3));
    assert_eq!(log.state("main"), log.state("br"));
    let mut log = log_with_v12_merge();
    log.pick("tx-m", "main", "ann", "k1").unwrap().unwrap();
    assert_eq!(block(&log.state("main"), "cap1").source, source(0, 3));
    // A copy of the copy: main's pick, picked again onto a third branch forked before it.
    log.fork("third", "main", 0);
    log.pick("k1", "third", "ann", "k2").unwrap().unwrap();
    assert_eq!(block(&log.state("third"), "cap1").source, source(0, 3));
    // A fresh merge, written now, drops the source.
    let mut log = MemLog::new(with_captions());
    log.commit("main", "m2", "ann", vec![merge(false)]);
    assert_eq!(block(&log.state("main"), "cap1").source, None);
}
