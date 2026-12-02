//! `Store::commit` with `seenRev` (arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 3): a
//! write is judged over `(min(seenRev, baseRev), head]` against the records of other authors
//! there (`fin_core::rebase::judge_rewinding`), and a stale one is never remapped: when its
//! rebase over `(baseRev, head]` changes its ops it is refused `MOVED_SINCE_SEEN`, whoever wrote
//! the records between. The cursor travels with the generation it was read at
//! (`CommitOpts::seen_generation`), checked under the write lock. Two authors on one branch,
//! `ann` (the writer) and `bob`, on a real store.

use crate::integration_support;

use fin_core::{
    CommittedTx, CoreError, DeleteMode, Edge, InsertMode, ItemBody, ItemDelete, ItemInsert,
    ItemSlide, Op, ParamSet, ParamValue, Rational, SCHEMA_VERSION, TrackAdd, TrackKind, TrimMode,
    Tx,
};
use fin_store::{CommitOpts, Generation, MAIN, Store};
use serde_json::{Value, json};
use tempfile::TempDir;

fn secs(s: i64) -> Rational {
    Rational::from_int(s)
}

fn tx(id: &str, author: &str, base_rev: u64, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: author.into(),
        branch: MAIN.into(),
        base_rev,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    }
}

/// `ann`'s write planned at `base`, her cursor at `seen`.
fn seen_tx(id: &str, author: &str, base: u64, seen: u64, ops: Vec<Op>) -> Tx {
    Tx {
        seen_rev: Some(seen),
        ..tx(id, author, base, ops)
    }
}

fn asset(id: &str) -> Op {
    let mut op = integration_support::asset("/m/a.mov");
    if let Op::AssetAdd(a) = &mut op {
        a.id = id.into();
    }
    op
}

fn clip(id: &str, asset: &str, at: i64, len: i64, mode: InsertMode) -> Op {
    ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: secs(at),
        duration: secs(len),
        mode,
        body: ItemBody::Clip {
            asset: asset.into(),
            source_in: secs(0),
            speed: secs(1),
        },
    }
    .into()
}

fn opacity(item: &str, v: f64) -> Op {
    ParamSet {
        item: item.into(),
        path: "opacity".into(),
        value: Some(ParamValue::Number(v)),
    }
    .into()
}

/// `item`'s end pulled in by `by` seconds, leaving a gap (no shift).
fn trim(item: &str, by: i64) -> Op {
    fin_core::ItemTrim {
        item: item.into(),
        edge: Edge::End,
        delta: secs(-by),
        mode: TrimMode::Overwrite,
        alone: false,
    }
    .into()
}

fn lift(item: &str) -> Op {
    ItemDelete {
        item: item.into(),
        mode: DeleteMode::Lift,
    }
    .into()
}

fn track_at(id: &str, index: u32) -> Op {
    TrackAdd {
        id: id.into(),
        timeline: "tl1".into(),
        kind: TrackKind::Video,
        index: Some(index),
        name: None,
    }
    .into()
}

/// `id` as `s` mints it: `c1` → `c1_<tag>`.
fn tg(s: &Store, id: &str) -> String {
    let tag = s.namespace().map_or_else(
        || fin_core::ids::device_tag(s.project_id(), s.server_id(), 0),
        |(_, t)| t,
    );
    format!("{id}_{tag}")
}

/// Main at rev 2: `ann`'s asset (rev 1), then her clips `c1` [0,10), `c2` [10,20), `c3`
/// [20,30) on `t1` (rev 2). `seen` names the commit opts with the branch's generation.
struct P {
    _tmp: TempDir,
    s: Store,
    a1: String,
    c: [String; 3],
    branch: String,
}

fn project() -> P {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("server-data");
    let dir = tmp.path().join("p");
    let mut s = Store::create(&data, &dir, "Demo", secs(30), None).unwrap();
    let first = s.commit(tx("m1", "ann", 0, vec![asset("$a")])).unwrap();
    let a1 = first.bindings["$a"].clone();
    let ov = InsertMode::Overwrite;
    let clips = s
        .commit(tx(
            "m2",
            "ann",
            1,
            vec![
                clip("$c1", &a1, 0, 10, ov),
                clip("$c2", &a1, 10, 10, ov),
                clip("$c3", &a1, 20, 10, ov),
            ],
        ))
        .unwrap();
    let c = ["$c1", "$c2", "$c3"].map(|k| clips.bindings[k].clone());
    P {
        _tmp: tmp,
        s,
        a1,
        c,
        branch: first.tx.branch,
    }
}

impl P {
    fn opts(&self) -> CommitOpts {
        CommitOpts {
            expect_rev: None,
            active_only: false,
            seen_generation: Some(self.s.generation_token(MAIN)),
        }
    }

    /// `t` committed with the branch's generation as its cursor's.
    fn send(&mut self, t: Tx) -> Result<CommittedTx, CoreError> {
        let opts = self.opts();
        self.s
            .commit_expecting(t, None, &opts)
            .map_err(CoreError::from)
    }

    /// `ops` committed by `bob` at the head, without a cursor.
    fn bob(&mut self, id: &str, ops: Vec<Op>) -> CommittedTx {
        let head = self.s.head(MAIN);
        self.s.commit(tx(id, "bob", head, ops)).unwrap()
    }

    fn ann(&mut self, id: &str, ops: Vec<Op>) -> CommittedTx {
        let head = self.s.head(MAIN);
        self.s.commit(tx(id, "ann", head, ops)).unwrap()
    }
}

/// The error's first conflict: `(reason, againstTx)`.
fn first(e: &CoreError) -> (String, Value) {
    assert_eq!(e.code, "CONFLICT", "{e:?}");
    (
        e.details["reason"].as_str().unwrap().to_string(),
        e.details["againstTx"].clone(),
    )
}

/// `details.since` of the error's first conflict.
fn since(e: &CoreError) -> Value {
    e.details["conflicts"][0]["details"]["since"].clone()
}

// ---- 3.1 ----

#[test]
fn fresh_write_over_unseen_change_is_refused() {
    let mut p = project();
    let c1 = p.c[0].clone();
    let b1 = p.bob("b1", vec![opacity(&c1, 0.5)]);
    let e = p
        .send(seen_tx("k1", "ann", 3, 2, vec![trim(&c1, 2)]))
        .unwrap_err();
    assert_eq!(
        first(&e),
        ("CHANGED_SINCE_SEEN".to_string(), json!("b1")),
        "{e:?}"
    );
    assert_eq!(
        e.details["seen"],
        json!({ "seenRev": 2, "baseRev": 3, "head": 3, "branch": p.branch })
    );
    let since = since(&e);
    assert_eq!(since["author"], "bob", "{e:?}");
    assert_eq!(since["rev"], b1.rev);
    assert!(
        since["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["id"] == c1.as_str()),
        "{e:?}"
    );
    assert_eq!(p.s.head(MAIN), 3, "nothing committed");
}

#[test]
fn nothing_is_committed_or_allocated_on_refusal() {
    let mut p = project();
    let (c1, a1) = (p.c[0].clone(), p.a1.clone());
    p.bob("b1", vec![opacity(&c1, 0.5)]);
    let ops = vec![clip("$n", &a1, 40, 2, InsertMode::Overwrite), trim(&c1, 2)];
    let e = p.send(seen_tx("k1", "ann", 3, 2, ops)).unwrap_err();
    assert_eq!(e.code, "CONFLICT", "{e:?}");
    assert_eq!(e.details["opIndex"], 1, "{e:?}");
    assert_eq!(p.s.head(MAIN), 3);
    // The next clip takes the id the refused write would have: none was consumed.
    let ok = p
        .send(seen_tx(
            "k2",
            "ann",
            3,
            3,
            vec![clip("$m", &a1, 40, 2, InsertMode::Overwrite)],
        ))
        .unwrap();
    assert_eq!(ok.bindings["$m"], tg(&p.s, "c4"));
}

#[test]
fn own_commits_between_do_not_refuse() {
    let mut p = project();
    let c1 = p.c[0].clone();
    p.ann("a3", vec![opacity(&c1, 0.5)]);
    let ok = p
        .send(seen_tx("k1", "ann", 3, 2, vec![trim(&c1, 2)]))
        .unwrap();
    assert_eq!(ok.rev, 4);
}

#[test]
fn no_seen_rev_rebases_as_before() {
    let mut p = project();
    let c1 = p.c[0].clone();
    p.bob("b1", vec![opacity(&c1, 0.5)]);
    let ok = p.s.commit(tx("k1", "ann", 2, vec![trim(&c1, 2)])).unwrap();
    assert_eq!((ok.rev, ok.tx.base_rev, ok.tx.seen_rev), (4, 3, None));
}

/// #350 through the store: planned at rev 2 (her cursor), a ripple insert by bob lands
/// before it; her overwrite past the end would be remapped 3 s later. Refused instead.
#[test]
fn stale_tx_is_refused_not_remapped() {
    let mut p = project();
    let a1 = p.a1.clone();
    p.bob("b1", vec![clip("$r", &a1, 0, 3, InsertMode::Ripple)]);
    let ours = vec![clip("$o", &a1, 40, 2, InsertMode::Overwrite)];
    let e = p
        .send(seen_tx("k1", "ann", 2, 2, ours.clone()))
        .unwrap_err();
    assert_eq!(
        first(&e),
        ("MOVED_SINCE_SEEN".to_string(), json!("b1")),
        "{e:?}"
    );
    assert_eq!(since(&e)["author"], "bob");
    assert_eq!(p.s.head(MAIN), 3);
    // Without a cursor the same write is remapped, as before.
    let ok = p.s.commit(tx("k2", "ann", 2, ours)).unwrap();
    let Op::ItemInsert(i) = &ok.tx.ops[0] else {
        panic!("{ok:?}")
    };
    assert_eq!(i.at, secs(43));
}

#[test]
fn seen_rev_above_base_uses_the_base() {
    let mut p = project();
    let (c1, c2) = (p.c[0].clone(), p.c[1].clone());
    p.bob("b1", vec![opacity(&c1, 0.5)]);
    // Planned at 2, read at 3 since: the plan never saw bob's record.
    let e = p
        .send(seen_tx("k1", "ann", 2, 3, vec![trim(&c1, 2)]))
        .unwrap_err();
    assert_eq!(first(&e).1, json!("b1"), "{e:?}");
    assert_eq!(
        (&e.details["seen"]["seenRev"], &e.details["seen"]["baseRev"]),
        (&json!(3), &json!(2))
    );
    // What bob did not touch commits, with the seenRev as sent.
    let ok = p
        .send(seen_tx("k2", "ann", 2, 3, vec![trim(&c2, 2)]))
        .unwrap();
    assert_eq!((ok.tx.base_rev, ok.tx.seen_rev), (3, Some(3)));
}

#[test]
fn seen_rev_above_head_is_base_rev_ahead() {
    let mut p = project();
    let c1 = p.c[0].clone();
    let e = p
        .send(seen_tx("k1", "ann", 2, 9, vec![trim(&c1, 2)]))
        .unwrap_err();
    assert_eq!(e.code, "BASE_REV_AHEAD", "{e:?}");
    assert_eq!(e.details["field"], "seenRev");
    assert_eq!(e.details["seenRev"], 9);
    assert_eq!(e.details["head"], 2);
}

/// Main with `n` records of bob's (assets) above `project()`'s two.
fn long(n: usize) -> P {
    let mut p = project();
    for i in 0..n {
        p.bob(&format!("b{i}"), vec![asset("$x")]);
    }
    p
}

#[test]
fn window_past_the_cap_is_seen_too_old() {
    let max = fin_core::rebase::SEEN_WINDOW_MAX as u64;
    let mut p = long(max as usize);
    let head = p.s.head(MAIN);
    assert_eq!(head, max + 2);
    let c1 = p.c[0].clone();
    // A window of one more record than the cap.
    let e = p
        .send(seen_tx("k1", "ann", head, 1, vec![trim(&c1, 2)]))
        .unwrap_err();
    assert_eq!(
        first(&e),
        ("SEEN_TOO_OLD".to_string(), Value::Null),
        "{e:?}"
    );
    assert!(e.fix.as_deref().unwrap().contains("read the branch again"));
    // At the cap the window is judged: bob's assets met nothing of hers.
    let ok = p
        .send(seen_tx("k2", "ann", head, 2, vec![trim(&c1, 2)]))
        .unwrap();
    assert_eq!(ok.rev, head + 1);
}

#[test]
fn over_cap_window_reads_no_record() {
    let max = fin_core::rebase::SEEN_WINDOW_MAX as u64;
    let mut p = long(max as usize);
    let head = p.s.head(MAIN);
    let c1 = p.c[0].clone();
    Store::seen_window_reads_for_test();
    let e = p
        .send(seen_tx("k1", "ann", head, 0, vec![trim(&c1, 2)]))
        .unwrap_err();
    assert_eq!(first(&e).0, "SEEN_TOO_OLD", "{e:?}");
    assert_eq!(Store::seen_window_reads_for_test(), 0, "no record decoded");
    // A judged window reads its records.
    p.send(seen_tx("k2", "ann", head, head - 1, vec![trim(&c1, 2)]))
        .unwrap();
    assert!(Store::seen_window_reads_for_test() > 0);
}

/// The store's own cap, alone (#661): a write that does not apply at the head never reaches
/// `judge_rewinding` (the apply's error is judged by what the failed op names), so only the
/// store's rev-distance check makes this over-cap window `SEEN_TOO_OLD` rather than the
/// apply's own error.
#[test]
fn store_cap_refuses_a_write_that_does_not_apply() {
    let max = fin_core::rebase::SEEN_WINDOW_MAX as u64;
    let mut p = long(max as usize);
    let head = p.s.head(MAIN);
    let bad = vec![trim("c9_nobody", 2)];
    let e = p
        .send(seen_tx("k1", "ann", head, 1, bad.clone()))
        .unwrap_err();
    assert_eq!(first(&e).0, "SEEN_TOO_OLD", "{e:?}");
    assert_eq!(e.details["seen"]["seenRev"], 1, "{e:?}");
    // Stale too: refused before the rebase runs.
    let e = p.send(seen_tx("k2", "ann", 2, 1, bad.clone())).unwrap_err();
    assert_eq!(first(&e).0, "SEEN_TOO_OLD", "{e:?}");
    // Within the cap the same write is the apply's own error.
    let e = p.send(seen_tx("k3", "ann", head, 2, bad)).unwrap_err();
    assert_ne!(e.code, "CONFLICT", "{e:?}");
    assert_eq!(p.s.head(MAIN), head);
}

/// Each record of a judged window is decoded once (#661): its committed form and its
/// inverse come from one read of its bytes.
#[test]
fn window_records_are_decoded_once() {
    let mut p = long(5);
    let head = p.s.head(MAIN);
    let c1 = p.c[0].clone();
    Store::seen_window_reads_for_test();
    p.send(seen_tx("k1", "ann", head, 2, vec![trim(&c1, 2)]))
        .unwrap();
    assert_eq!(Store::seen_window_reads_for_test(), head - 2);
    // Stale: the window is `(min(seenRev, baseRev), head]`, read once for the judge and the
    // rebase both.
    let head = p.s.head(MAIN);
    p.send(seen_tx("k2", "ann", 4, 3, vec![trim(&p.c[1].clone(), 2)]))
        .unwrap();
    assert_eq!(Store::seen_window_reads_for_test(), head - 3);
}

/// A stale write whose base `lineage::state_near_head` builds forward from a snapshot
/// (#661): base 201 is one record past the snapshot at 200 and five below the head, so the
/// replay is shorter than the rewind. The judge rebuilds its states from the head with the
/// inverses; the two must agree, so the answer is a clean refusal or a commit, never
/// `INVALID_FORMAT`.
#[test]
fn stale_write_on_a_forward_built_base() {
    let every = fin_store::SNAPSHOT_EVERY;
    let mut p = long((every - 2 + 1) as usize);
    let (c1, c2) = (p.c[0].clone(), p.c[1].clone());
    assert_eq!(p.s.head(MAIN), every + 1);
    p.bob("b-a", vec![asset("$y")]);
    let b1 = p.bob("b-op", vec![opacity(&c1, 0.5)]);
    for i in 0..3 {
        p.bob(&format!("b-z{i}"), vec![asset("$z")]);
    }
    let head = p.s.head(MAIN);
    assert_eq!(head, every + 6);
    let base = every + 1;
    let e = p
        .send(seen_tx("k1", "ann", base, base, vec![trim(&c1, 2)]))
        .unwrap_err();
    assert_eq!(e.code, "CONFLICT", "{e:?}");
    assert_eq!(first(&e).1, json!("b-op"), "{e:?}");
    assert_eq!(since(&e)["rev"], b1.rev, "{e:?}");
    assert_eq!(p.s.head(MAIN), head);
    // What bob did not touch commits, rebased onto the head.
    let ok = p
        .send(seen_tx("k2", "ann", base, base, vec![trim(&c2, 2)]))
        .unwrap();
    assert_eq!((ok.rev, ok.tx.seen_rev), (head + 1, Some(base)));
}

/// A `seenGeneration` without `seenRev` is not checked (#661): the server strips a kept
/// principal's own `seenRev` from its payload (it stamps the window itself, or, without a
/// cursor or a generation, sends the write unjudged) and leaves the payload's
/// `seenGeneration` beside it, so a refusal here would refuse a write for a field the
/// server removed.
#[test]
fn seen_generation_without_seen_rev_is_ignored() {
    let mut p = project();
    let c1 = p.c[0].clone();
    // A generation that matches nothing: never read, so never refused.
    let opts = CommitOpts {
        expect_rev: None,
        active_only: false,
        seen_generation: Some(Generation {
            incarnation: "elsewhere".into(),
            n: 9,
        }),
    };
    let ok =
        p.s.commit_expecting(tx("k1", "ann", 2, vec![trim(&c1, 2)]), None, &opts)
            .unwrap();
    assert_eq!((ok.rev, ok.tx.seen_rev), (3, None));
    assert_eq!(p.s.take_seen_through(), None);
}

#[test]
fn dry_run_reports_the_same_conflict() {
    let mut p = project();
    let c1 = p.c[0].clone();
    p.bob("b1", vec![opacity(&c1, 0.5)]);
    let t = seen_tx("k1", "ann", 3, 2, vec![trim(&c1, 2)]);
    let opts = p.opts();
    let dry: CoreError =
        p.s.plan_commit_expecting(t.clone(), None, &opts)
            .unwrap_err()
            .into();
    let real = p.send(t).unwrap_err();
    assert_eq!(
        (dry.code.as_str(), &dry.details),
        (real.code.as_str(), &real.details)
    );
}

#[test]
fn keyed_retry_of_a_committed_tx_answers_it_whatever_its_seen_rev() {
    let mut p = project();
    let c1 = p.c[0].clone();
    let done = p
        .send(seen_tx("k1", "ann", 2, 2, vec![trim(&c1, 2)]))
        .unwrap();
    p.bob("b1", vec![opacity(&c1, 0.5)]);
    for seen in [0, 2, 99] {
        let again = p
            .send(seen_tx("k1", "ann", 2, seen, vec![trim(&c1, 2)]))
            .unwrap();
        assert_eq!(again, done, "seenRev {seen}");
    }
    // Without a generation too: the dedupe comes first.
    let again =
        p.s.commit(seen_tx("k1", "ann", 2, 0, vec![trim(&c1, 2)]))
            .unwrap();
    assert_eq!(again, done);
}

#[test]
fn rebase_conflict_names_the_author() {
    let mut p = project();
    let c1 = p.c[0].clone();
    let b1 = p.bob("b1", vec![lift(&c1)]);
    let e: CoreError =
        p.s.commit(tx("k1", "ann", 2, vec![trim(&c1, 2)]))
            .unwrap_err()
            .into();
    assert_eq!(first(&e), ("REMOVED".to_string(), json!("b1")), "{e:?}");
    let since = since(&e);
    assert_eq!(
        (&since["rev"], &since["author"]),
        (&json!(b1.rev), &json!("bob"))
    );
    assert!(e.details.get("seen").is_none(), "no cursor, no window");
}

#[test]
fn stored_record_holds_seen_rev() {
    let mut p = project();
    let c1 = p.c[0].clone();
    let ok = p
        .send(seen_tx("k1", "ann", 2, 2, vec![trim(&c1, 2)]))
        .unwrap();
    assert_eq!(ok.tx.seen_rev, Some(2));
    let (_, log) = p.s.ops_since_at(MAIN, 2).unwrap();
    assert_eq!(log[0].clone().into_committed().tx.seen_rev, Some(2));
}

// ---- 3.0 (review fixes) ----

/// Bob slides `c3` back 2 s after her base: the track's end moves with no shift, so the
/// engine would carry her append from 30 s to 28 s. Refused.
#[test]
fn shiftless_slide_after_base_is_refused() {
    let mut p = project();
    let (c3, a1) = (p.c[2].clone(), p.a1.clone());
    let slide: Op = ItemSlide {
        item: c3,
        delta: secs(-2),
        sides: None,
    }
    .into();
    p.bob("b1", vec![slide]);
    let ours = vec![clip("$x", &a1, 30, 1, InsertMode::Overwrite)];
    let e = p.send(seen_tx("k1", "ann", 2, 2, ours)).unwrap_err();
    assert_eq!(
        first(&e),
        ("MOVED_SINCE_SEEN".to_string(), json!("b1")),
        "{e:?}"
    );
    assert_eq!(since(&e)["author"], "bob");
    assert_eq!(p.s.head(MAIN), 3);
}

/// Her own ripple insert after the base would remap her later write: refused too, naming
/// her record (the first after the base).
#[test]
fn same_author_remap_is_refused_too() {
    let mut p = project();
    let a1 = p.a1.clone();
    p.ann("a3", vec![clip("$r", &a1, 0, 3, InsertMode::Ripple)]);
    let ours = vec![clip("$o", &a1, 40, 2, InsertMode::Overwrite)];
    let e = p.send(seen_tx("k1", "ann", 2, 2, ours)).unwrap_err();
    assert_eq!(
        first(&e),
        ("MOVED_SINCE_SEEN".to_string(), json!("a3")),
        "{e:?}"
    );
    assert_eq!(since(&e)["author"], "ann");
}

/// Bob added a track below hers after her base: the slot she named is resolved elsewhere at
/// the head. Refused, naming bob.
#[test]
fn list_slot_resolved_elsewhere_is_refused() {
    let mut p = project();
    p.bob("b1", vec![track_at("$tb", 0)]);
    let e = p
        .send(seen_tx("k1", "ann", 2, 2, vec![track_at("$ta", 1)]))
        .unwrap_err();
    assert_eq!(
        first(&e),
        ("MOVED_SINCE_SEEN".to_string(), json!("b1")),
        "{e:?}"
    );
    assert_eq!(since(&e)["author"], "bob");
    assert_eq!(p.s.head(MAIN), 3);
}

#[test]
fn unchanged_rebase_commits() {
    let mut p = project();
    let (c1, c2) = (p.c[0].clone(), p.c[1].clone());
    p.bob("b1", vec![opacity(&c2, 0.5)]);
    let sent = vec![trim(&c1, 2)];
    let ok = p.send(seen_tx("k1", "ann", 2, 2, sent.clone())).unwrap();
    assert_eq!((ok.rev, ok.tx.base_rev), (4, 3));
    assert_eq!(ok.tx.ops, sent);
}

#[test]
fn fresh_write_on_a_removed_target_names_the_author() {
    let mut p = project();
    let c1 = p.c[0].clone();
    let b1 = p.bob("b1", vec![lift(&c1)]);
    let e = p
        .send(seen_tx("k1", "ann", 3, 2, vec![trim(&c1, 2)]))
        .unwrap_err();
    assert_eq!(first(&e), ("REMOVED".to_string(), json!("b1")), "{e:?}");
    assert_eq!(since(&e)["author"], "bob");
    assert_eq!(since(&e)["rev"], b1.rev);
    assert_eq!(e.details["seen"]["seenRev"], 2);
    // An item nobody removed: the apply's own error, unchanged.
    let e = p
        .send(seen_tx("k2", "ann", 3, 2, vec![trim("c9_nobody", 2)]))
        .unwrap_err();
    assert_ne!(e.code, "CONFLICT", "{e:?}");
}

#[test]
fn seen_rev_without_generation_is_invalid() {
    let mut p = project();
    let c1 = p.c[0].clone();
    let e: CoreError =
        p.s.commit(seen_tx("k1", "ann", 2, 2, vec![trim(&c1, 2)]))
            .unwrap_err()
            .into();
    assert_eq!(e.code, "INVALID_OP", "{e:?}");
    assert_eq!(e.details["field"], "seenGeneration");
    assert_eq!(p.s.head(MAIN), 2);
}

// ---- the cursor's generation (#634 item 6) ----

mod rewound {
    use super::integration_support::diverge::{Split, split};
    use super::integration_support::{asset, commit, env};
    use super::*;

    /// F applied A's late `t1` at rev 2 (generation 0) and read the branch there; then F
    /// rewinds to B's `u1`, which is rev 2 again (generation 1). Returns F, the generation it
    /// read at, and its lease made writable.
    fn rewound_follower() -> (integration_support::Env, Store, Generation) {
        let e = env();
        let Split { mut f, .. } = split(
            &e,
            |_| {},
            |a| {
                commit(a, "t1", vec![asset("/m/t1.mov")]);
            },
            |b| {
                commit(b, "u1", vec![asset("/m/u1.mov")]);
            },
        );
        assert_eq!(f.head(MAIN), 2);
        let read = f.generation_token(MAIN);
        e.poll(&mut f);
        assert_eq!(f.generation(MAIN), read.n + 1, "F rewound");
        assert_eq!(f.head(MAIN), 2, "rev 2 exists again");
        f.set_test_lease(9, true);
        (e, f, read)
    }

    fn opts(g: &Generation) -> CommitOpts {
        CommitOpts {
            expect_rev: None,
            active_only: false,
            seen_generation: Some(g.clone()),
        }
    }

    #[test]
    fn cursor_of_a_rewound_line_is_history_rewound() {
        let (_e, mut f, read) = rewound_follower();
        let now = f.generation_token(MAIN);
        // Planned at the head of the new line (its generation), the cursor from the old one.
        let t = seen_tx("k1", "ann", 2, 2, vec![super::asset("$k")]);
        let e: CoreError = f
            .commit_expecting(t, Some(&now), &opts(&read))
            .unwrap_err()
            .into();
        assert_eq!(e.code, "HISTORY_REWOUND", "{e:?}");
        assert_eq!(e.details["seenRev"], 2);
        assert_eq!(e.details["baseRev"], 2);
        assert_eq!(f.head(MAIN), 2);
        // A cursor below the rewind still holds.
        let t = seen_tx("k2", "ann", 2, 1, vec![super::asset("$k")]);
        f.commit_expecting(t, Some(&now), &opts(&read)).unwrap();
    }

    /// #634 re-check: a rewind above the cursor (from rev 2, the cursor at 1) leaves the cursor
    /// valid; the own-records advance must not carry it past the rewind, where the next write
    /// would be refused. `seenThrough` stops below the first rewound rev.
    #[test]
    fn rewind_above_the_cursor_caps_seen_through() {
        let (_e, mut f, read) = rewound_follower();
        let now = f.generation_token(MAIN);
        // `test` read rev 1 of the old line and writes as `test`: (1, 2] holds only its own u1.
        let t = seen_tx("k1", "test", 2, 1, vec![super::asset("$k")]);
        let c = f.commit_expecting(t, Some(&now), &opts(&read)).unwrap();
        assert_eq!(c.rev, 3);
        assert_eq!(
            f.take_seen_through(),
            Some(1),
            "capped below the rewind from rev 2"
        );
        // The cursor it allows, (1, read), still holds; one at its own rev would not.
        let t = seen_tx("k2", "test", 3, 1, vec![super::asset("$k")]);
        f.commit_expecting(t, Some(&now), &opts(&read)).unwrap();
        let t = seen_tx("k3", "test", 4, 3, vec![super::asset("$k")]);
        let e: CoreError = f
            .commit_expecting(t, Some(&now), &opts(&read))
            .unwrap_err()
            .into();
        assert_eq!(e.code, "HISTORY_REWOUND", "{e:?}");
        // At the current generation nothing caps it.
        let t = seen_tx("k4", "test", 4, 4, vec![super::asset("$k")]);
        f.commit_expecting(t, Some(&now), &opts(&now)).unwrap();
        assert_eq!(f.take_seen_through(), Some(5));
    }

    #[test]
    fn rewind_between_stamp_and_commit_is_refused() {
        let (_e, mut f, read) = rewound_follower();
        // Stamped (cursor and base) before the rewind, committed after it: no base generation
        // sent, the cursor's still refuses.
        let t = seen_tx("k1", "ann", 2, 2, vec![super::asset("$k")]);
        let e: CoreError = f
            .commit_expecting(t, None, &opts(&read))
            .unwrap_err()
            .into();
        assert_eq!(e.code, "HISTORY_REWOUND", "{e:?}");
        assert_eq!(e.details["seenRev"], 2);
    }
}

// The own-records rule (#634; plan Task 4 point 8): a committed tx with `seenRev` answers
// `seenThrough`, the largest rev `t` in `[seenRev, rev]` with no other author's record in
// `(seenRev, t]`, from the window already read; nothing for a plan, a refusal or a retry.

/// `ann`'s opacity write at the head, her cursor at `seen`: committed, and its `seenThrough`.
fn ann_at(p: &mut P, id: &str, seen: u64, item: usize, v: f64) -> (CommittedTx, Option<u64>) {
    let head = p.s.head(MAIN);
    let op = opacity(&p.c[item].clone(), v);
    let c = p.send(seen_tx(id, "ann", head, seen, vec![op])).unwrap();
    (c, p.s.take_seen_through())
}

#[test]
fn own_commits_advance_the_cursor() {
    let mut p = project();
    let c2 = p.c[1].clone();
    p.ann("a3", vec![opacity(&c2, 0.5)]);
    let (c, through) = ann_at(&mut p, "k1", 2, 0, 0.4);
    assert_eq!((c.rev, through), (4, Some(4)));
    // Its own last record is no other author's: the next one goes on from there.
    let (c, through) = ann_at(&mut p, "k2", 4, 0, 0.3);
    assert_eq!((c.rev, through), (5, Some(5)));
}

#[test]
fn advance_stops_before_another_authors_record() {
    let mut p = project();
    let (c2, c3) = (p.c[1].clone(), p.c[2].clone());
    p.ann("a3", vec![opacity(&c2, 0.5)]);
    p.bob("b4", vec![opacity(&c3, 0.5)]);
    p.ann("a5", vec![opacity(&c2, 0.6)]);
    // Bob's record touched nothing hers does: committed, the cursor stops before it.
    let (c, through) = ann_at(&mut p, "k1", 2, 0, 0.4);
    assert_eq!((c.rev, through), (6, Some(3)));
}

#[test]
fn raced_other_commit_is_not_skipped() {
    let mut p = project();
    let (c1, c3) = (p.c[0].clone(), p.c[2].clone());
    // Ann plans at 2 having read 2; bob commits before her write lands.
    p.bob("b3", vec![opacity(&c3, 0.5)]);
    let c = p
        .send(seen_tx("k1", "ann", 2, 2, vec![opacity(&c1, 0.4)]))
        .unwrap();
    assert_eq!(c.rev, 4);
    assert_eq!(
        p.s.take_seen_through(),
        Some(2),
        "bob's record at 3 was never read"
    );
}

#[test]
fn deduped_answer_moves_nothing() {
    let mut p = project();
    let c1 = p.c[0].clone();
    let sent = seen_tx("k1", "ann", 2, 2, vec![opacity(&c1, 0.4)]);
    let opts = p.opts();
    // A plan answers none.
    p.s.plan_commit_expecting(sent.clone(), None, &opts)
        .unwrap();
    assert_eq!(p.s.take_seen_through(), None);
    p.send(sent.clone()).unwrap();
    assert_eq!(p.s.take_seen_through(), Some(3));
    // The retry of a committed txId is answered from the log: none.
    p.send(sent).unwrap();
    assert_eq!(p.s.take_seen_through(), None);
    // A refusal: none.
    p.bob("b4", vec![opacity(&c1, 0.9)]);
    assert!(
        p.send(seen_tx("k2", "ann", 4, 3, vec![opacity(&c1, 0.1)]))
            .is_err()
    );
    assert_eq!(p.s.take_seen_through(), None);
}

#[test]
fn a_retry_answered_before_the_write_clears_seen_through() {
    // #634 re-check: a retry of a committed txId sent in a shape normalising refuses is
    // answered from the log before any write; the last write's `seenThrough` must not stay.
    let mut p = project();
    let c1 = p.c[0].clone();
    p.send(seen_tx("k1", "ann", 2, 2, vec![opacity(&c1, 0.4)]))
        .unwrap();
    let mut retry = seen_tx("k1", "ann", 2, 2, vec![opacity(&c1, 0.4)]);
    retry.schema_version = 1;
    p.send(retry).unwrap();
    assert_eq!(p.s.take_seen_through(), None);
}

#[test]
fn lone_writer_past_1024_records_commits() {
    // Her own output never makes her window too old: each commit's `seenThrough` is her
    // next cursor (the server's move), and a write past `SEEN_WINDOW_MAX` records commits.
    let mut p = project();
    let max = fin_core::rebase::SEEN_WINDOW_MAX as u64;
    let mut seen = 2;
    for i in 0..max + 8 {
        let (c, through) = ann_at(
            &mut p,
            &format!("k{i}"),
            seen,
            (i % 3) as usize,
            (i % 10) as f64 / 10.0,
        );
        assert_eq!(through, Some(c.rev));
        seen = c.rev;
    }
    assert!(p.s.head(MAIN) > max + 2);
    // A cursor left at 2 is the one that is too old.
    let e = p
        .send(seen_tx(
            "old",
            "ann",
            p.s.head(MAIN),
            2,
            vec![opacity(&p.c[0].clone(), 0.2)],
        ))
        .unwrap_err();
    assert_eq!(first(&e).0, "SEEN_TOO_OLD", "{e:?}");
}

/// A branch `b` forked from main's head by ann (her `branch` record is main's rev 3), with
/// bob's opacity on `c3` committed on it: its record's txId is `b1`.
fn bob_on_a_branch(p: &mut P) -> String {
    let made =
        p.s.create_branch(fin_store::BranchCreate {
            tx_id: "mk".into(),
            author: "ann".into(),
            name: Some("b".into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .unwrap();
    let b = made.branch.id;
    let head = p.s.head(&b);
    let c3 = p.c[2].clone();
    let mut t = tx("b1", "bob", head, vec![opacity(&c3, 0.5)]);
    t.branch = b.clone();
    p.s.commit(t).unwrap();
    b
}

/// #746: a copy ann made of bob's record (a merge or a cherry-pick: hers, without `seenRev`)
/// carries his change, which she never read. Her next write, from her cursor below it, is
/// judged over it as over his record, and when it commits its `seenThrough` stops below the
/// copy: the copy's content is not seen.
#[test]
fn the_cursor_does_not_advance_past_a_copy() {
    for pick in [false, true] {
        let mut p = project();
        let b = bob_on_a_branch(&mut p);
        if pick {
            p.s.cherry_pick(fin_store::CherryPickReq {
                tx_id: "cp".into(),
                author: "ann".into(),
                origin: "b1".into(),
                into: MAIN.into(),
                dry_run: false,
                args_hash: None,
            })
            .unwrap();
        } else {
            p.s.merge(fin_store::MergeReq {
                tx_id: "mg".into(),
                author: "ann".into(),
                from: b,
                into: MAIN.into(),
                skip_conflicting: false,
                include: None,
                source_up_to: None,
                dry_run: false,
                args_hash: None,
                source_generation: None,
            })
            .unwrap();
        }
        // The `branch` record is the branch's own (spec 4 §4.9.2): main's revs are 1, 2 and
        // the copy.
        assert_eq!(p.s.head(MAIN), 3, "pick {pick}: the copy is main's rev 3");
        // The cursor stops below the copy (3).
        let (c, through) = ann_at(&mut p, &format!("k{pick}"), 2, 0, 0.4);
        assert_eq!((c.rev, through), (4, Some(2)), "pick {pick}");
        // What the copy changed is his: her write on it is refused, naming her copy.
        let c3 = p.c[2].clone();
        let e = p
            .send(seen_tx("k9", "ann", 4, 2, vec![opacity(&c3, 0.1)]))
            .unwrap_err();
        assert_eq!(first(&e).0, "SAME_PARAM", "pick {pick}: {e:?}");
        assert_eq!(since(&e)["author"], "ann", "pick {pick}");
        assert!(
            format!("{e:?}").contains("your own undo, redo or copy"),
            "pick {pick}: {e:?}"
        );
        // Her re-read lists the copy, so an agent's ack past it delivers what it copied.
        let sum = p.s.seen_summary(MAIN, 2, 3, "ann").unwrap();
        assert_eq!(sum.through, 3, "pick {pick}");
        assert_eq!(
            sum.others.iter().map(|n| n.rev).collect::<Vec<_>>(),
            [3],
            "pick {pick}"
        );
    }
}

/// Model-owner review of U2 stage 2, change 2 (spec 4 §4.9.2 "Seen-rev"): a branch's
/// `branch` record (its first) and its `branchSet` records are metadata, frames for every
/// author: ann creates `b` and later renames it, bob writes on `b` from cursors below each,
/// and neither record is a seen notice for him nor stops his cursor.
#[test]
fn branch_records_are_frames_for_every_author() {
    let mut p = project();
    let b =
        p.s.create_branch(fin_store::BranchCreate {
            tx_id: "mk".into(),
            author: "ann".into(),
            name: Some("b".into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .unwrap()
        .branch
        .id;
    assert_eq!(p.s.head(&b), 3, "the branch record is b's rev 3");
    let bob_on_b = |p: &mut P, id: &str, seen: u64, v: f64| {
        let head = p.s.head(&b);
        let mut t = seen_tx(id, "bob", head, seen, vec![opacity(&p.c[2].clone(), v)]);
        t.branch = b.clone();
        let opts = CommitOpts {
            expect_rev: None,
            active_only: false,
            seen_generation: Some(p.s.generation_token(&b)),
        };
        let c = p.s.commit_expecting(t, None, &opts).unwrap();
        (c.rev, p.s.take_seen_through())
    };

    let sum = p.s.seen_summary(&b, 2, 3, "bob").unwrap();
    assert_eq!(
        (sum.through, sum.others.len()),
        (3, 0),
        "no notice of ann's branch record"
    );
    assert_eq!(
        bob_on_b(&mut p, "b1", 2, 0.5),
        (4, Some(4)),
        "his cursor passes it"
    );

    p.s.set_branch(fin_store::BranchSet {
        tx_id: "rn".into(),
        author: "ann".into(),
        branch: b.clone(),
        name: Some("b2".into()),
        archived: None,
        dry_run: false,
        args_hash: None,
        expect_head: None,
    })
    .unwrap();
    assert_eq!(p.s.head(&b), 5, "the rename is b's rev 5");
    let sum = p.s.seen_summary(&b, 4, 5, "bob").unwrap();
    assert_eq!(
        (sum.through, sum.others.len()),
        (5, 0),
        "no notice of ann's rename"
    );
    assert_eq!(
        bob_on_b(&mut p, "b2", 4, 0.6),
        (6, Some(6)),
        "his cursor passes it"
    );
}
