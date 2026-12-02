//! `Tx.seenRev`, `Tx.stack` and `Tx.subject` (arch D41 #303, D44 #309): optional record
//! fields first written at schema 9. A tx without them keeps its bytes (the pinned record of
//! `tx_via.rs` too); a rebase keeps all three (the same write); a record a history planner
//! makes (undo, redo, undo-to, pick, merge, revert) has none of them; the strict field check
//! knows them.
// Some tests here pin the real schema's bytes and are off in the test-only skew builds (#317),
// which leaves their helpers unused there.
#![cfg_attr(
    any(feature = "test-skew-additive", feature = "test-skew-breaking"),
    allow(unused_imports, dead_code)
)]

use crate::common;

use common::memlog::MemLog;
use common::*;
use fin_core::{
    CommittedTx, MemIds, Op, Project, Tx, apply_tx, check_tx_fields, rebase_tx, subject_id_ok,
};
use serde_json::{Value, json};

/// The bytes of [`common::tx`] with no ops, as written before these fields existed.
const PINNED: &str = concat!(
    r#"{"txId":"tx-test","author":"test","branch":"main","baseRev":0,"schemaVersion":14,"#,
    r#""ops":[]}"#,
);

fn bare() -> Tx {
    tx(vec![])
}

#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn seen_rev_absent_keeps_bytes() {
    let t = bare();
    assert_eq!(t.seen_rev, None);
    assert_eq!(serde_json::to_string(&t).unwrap(), PINNED);
    let back: Tx = serde_json::from_str(PINNED).unwrap();
    assert_eq!(back, t);
}

#[test]
fn seen_rev_round_trips() {
    let t = Tx {
        seen_rev: Some(7),
        ..bare()
    };
    let s = serde_json::to_string(&t).unwrap();
    assert!(s.contains(r#""seenRev":7"#), "{s}");
    assert_eq!(serde_json::from_str::<Tx>(&s).unwrap(), t);
    // Zero is a rev like any other (a blind first write), not an absent field.
    let zero = Tx {
        seen_rev: Some(0),
        ..bare()
    };
    let s = serde_json::to_string(&zero).unwrap();
    assert!(s.contains(r#""seenRev":0"#), "{s}");
    assert_eq!(serde_json::from_str::<Tx>(&s).unwrap(), zero);
}

#[cfg(not(any(feature = "test-skew-additive", feature = "test-skew-breaking")))]
#[test]
fn stack_and_subject_absent_keep_bytes() {
    let t = bare();
    assert_eq!((&t.stack, &t.subject), (&None, &None));
    let s = serde_json::to_string(&t).unwrap();
    assert!(!s.contains("stack") && !s.contains("subject"), "{s}");
    assert_eq!(s, PINNED);
}

#[test]
fn subject_round_trips() {
    let t = Tx {
        stack: Some("agent:editor:s1".into()),
        subject: Some("owner".into()),
        ..bare()
    };
    let s = serde_json::to_string(&t).unwrap();
    assert!(s.contains(r#""stack":"agent:editor:s1""#), "{s}");
    assert!(s.contains(r#""subject":"owner""#), "{s}");
    assert_eq!(serde_json::from_str::<Tx>(&s).unwrap(), t);
}

/// The subject id grammar, pinned by one list that contracts' `SubjectIdSchema` tests too
/// (`principal-is.test.ts`, #645).
#[test]
fn subject_id_grammar() {
    let cases: Value =
        serde_json::from_str(include_str!("data/subject-ids.json")).expect("subject-ids.json");
    let list = |k: &str| -> Vec<String> {
        cases[k]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap().to_string())
            .collect()
    };
    let (ok, bad) = (list("ok"), list("bad"));
    assert!(!ok.is_empty() && !bad.is_empty());
    for s in &ok {
        assert!(subject_id_ok(s), "{s:?} is a subject id");
    }
    for s in &bad {
        assert!(!subject_id_ok(s), "{s:?} is not a subject id");
    }
}

/// The record at `rev` with `ops` applied to `p`, by `author`.
fn commit(p: &Project, ops: Vec<Op>, rev: u64, author: &str) -> (Project, CommittedTx) {
    let mut t = tx(ops);
    t.tx_id = format!("tx-{rev}");
    t.author = author.into();
    t.base_rev = rev - 1;
    let a = apply_tx(p, &t, &mut MemIds::after(p)).unwrap();
    let c = CommittedTx {
        min_schema_version: None,
        rev,
        tx: t,
        diff: a.diff,
        bindings: a.bindings,
        link: None,
    };
    (a.project, c)
}

#[test]
fn rebase_keeps_seen_rev() {
    let base = with_clips(&[10, 10]);
    let (head, c1) = commit(&base, vec![delete("c1")], 1, "bob");
    let mut stale = tx(vec![trim("c2", fin_core::Edge::End, secs(-2))]);
    stale.tx_id = "tx-b".into();
    stale.author = "alice".into();
    stale.seen_rev = Some(0);
    stale.stack = Some("agent:editor:s1".into());
    stale.subject = Some("owner".into());
    let r = rebase_tx(&base, &head, &stale, &[c1], &mut MemIds::after(&head)).unwrap();
    assert_eq!(r.tx.base_rev, 1, "rebased to the head");
    assert_eq!(
        (
            r.tx.seen_rev,
            r.tx.stack.as_deref(),
            r.tx.subject.as_deref()
        ),
        (Some(0), Some("agent:editor:s1"), Some("owner")),
        "the same write keeps what its author read, its stack and its subject"
    );
}

fn assert_planned(t: &Tx) {
    assert_eq!(
        (t.seen_rev, &t.stack, &t.subject),
        (None, &None, &None),
        "a planned record ({}) carries none",
        t.tx_id
    );
}

#[test]
fn undo_plan_has_no_seen_rev() {
    let mut log = MemLog::new(with_clips(&[10, 10]));
    log.commit("main", "e1", "alice", vec![delete("c1")]);
    let u = log.undo("main", "alice", "u1").unwrap();
    assert_planned(&u.record.intent);
    let r = log.redo("main", "alice", "r1").unwrap();
    assert_planned(&r.record.intent);
}

/// `br1` forked from `main` at 0 with `e1`, by `alice`, carrying all three fields.
fn stamped_branch() -> MemLog {
    let mut log = MemLog::new(with_clips(&[10, 10]));
    log.fork("br1", "main", 0);
    log.try_commit_with("br1", "e1", "alice", vec![delete("c1")], |t| {
        t.seen_rev = Some(0);
        t.stack = Some("agent:editor:s1".into());
        t.subject = Some("owner".into());
    })
    .unwrap();
    log
}

#[test]
fn pick_plan_has_no_seen_rev() {
    let mut log = stamped_branch();
    let k = log.pick("e1", "main", "dave", "k1").unwrap().unwrap();
    assert_planned(&k.record.intent);
}

#[test]
fn merge_plan_has_no_seen_rev() {
    let mut log = stamped_branch();
    let plan = log.merge("br1", "main", "dave", "m1", false).unwrap();
    assert!(!plan.planned.is_empty());
    for p in &plan.planned {
        assert_planned(&p.intent);
    }
}

#[test]
fn revert_plan_has_no_seen_rev() {
    let mut log = stamped_branch();
    log.merge("br1", "main", "dave", "m1", false).unwrap();
    let v = log.revert("m1", "main", "dave", "v1").unwrap().unwrap();
    assert_planned(&v.record.intent);
}

#[test]
fn undo_to_plan_has_no_seen_rev() {
    let mut log = MemLog::new(with_clips(&[10, 10]));
    let cp = log.checkpoint("main", "cp", "alice", "before");
    log.try_commit_with("main", "e1", "alice", vec![delete("c1")], |t| {
        t.seen_rev = Some(cp);
        t.stack = Some("agent:editor:s1".into());
        t.subject = Some("owner".into());
    })
    .unwrap();
    let u = log.undo_to("main", "alice", cp, "u1").unwrap();
    assert_planned(&u.record.intent);
}

/// `check_tx_fields` on `input`, decoded and encoded again as fin-node's `parse_tx` does.
fn strict(input: Value) -> Result<(), fin_core::CoreError> {
    let t: Tx = serde_json::from_value(input.clone()).unwrap();
    check_tx_fields(&input, &serde_json::to_value(&t).unwrap())
}

#[test]
fn seen_rev_stack_and_subject_are_known_fields() {
    let mut input = serde_json::to_value(bare()).unwrap();
    input["seenRev"] = json!(3);
    input["stack"] = json!("agent:editor:s1");
    input["subject"] = json!("owner");
    strict(input.clone()).unwrap();
    input["note"] = json!("hi");
    let err = strict(input).unwrap_err();
    assert_eq!(err.code, "INVALID_OP");
    assert!(err.to_string().contains("note"), "{err}");
}
