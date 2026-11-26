//! Unit tests of the pending queue's internals (#321, #586): states the public API cannot reach.

use fin_core::{
    AssetAdd, CommittedTx, CoreError, InsertMode, ItemBody, ItemInsert, Op, Project, Rational, Tx,
};
use fin_store::{MAIN, Store};
use serde_json::json;

use crate::core::pending::{Event, Pending, State};

/// A project with asset `a1` (its id returned) on a fresh store, at its head rev.
fn project() -> (Project, u64, String, tempfile::TempDir) {
    let (_, p, rev, a1, tmp) = store();
    (p, rev, a1, tmp)
}

/// [`project`] with its store.
fn store() -> (Store, Project, u64, String, tempfile::TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::create(
        &tmp.path().join("data"),
        &tmp.path().join("p"),
        "Demo",
        Rational::from_int(30),
        None,
    )
    .unwrap();
    let asset = AssetAdd::media(
        "$a",
        fin_core::AssetLocation::project("media/a.mov"),
        Rational::from_int(60),
        Some(fin_core::VideoInfo::coded(64, 64, Rational::from_int(30))),
        None,
        "fp2:5aef96240bca5582e6fd0468879a26863d81d1c1fb602def55926ef33ec8bb1f",
    );
    let c = store
        .commit(Tx {
            tx_id: "x01".into(),
            author: "other".into(),
            branch: MAIN.into(),
            base_rev: 0,
            schema_version: fin_core::SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
            ops: vec![asset.into()],
        })
        .unwrap();
    let (rev, p) = store.snapshot(MAIN).unwrap();
    let a1 = c.bindings["$a"].clone();
    (store, p, rev, a1, tmp)
}

fn proposal(tx_id: &str, asset: &str, at: i64) -> String {
    let op: Op = ItemInsert {
        id: "$c".into(),
        track: "t1".into(),
        at: Rational::from_int(at),
        duration: Rational::from_int(1),
        mode: InsertMode::Ripple,
        body: ItemBody::Clip {
            asset: asset.into(),
            source_in: Rational::from_int(0),
            speed: Rational::from_int(1),
        },
    }
    .into();
    json!({"txId": tx_id, "author": "test", "branch": MAIN, "schemaVersion": fin_core::SCHEMA_VERSION, "ops": [op]})
        .to_string()
}

/// A head whose form does not apply in the frame is taken out alone: its error is not blamed
/// on the txs after it (#586).
#[test]
fn head_not_applying_in_its_frame_is_taken_out_alone() {
    let (p, rev, a1, _tmp) = project();
    let mut q = Pending::default();
    q.propose(&proposal("p1", &a1, 0), &p, rev, None).unwrap();
    q.mark_sent("p1", &p, rev, None, None, None).unwrap();
    q.propose(&proposal("p2", &a1, 0), &p, rev, None).unwrap();
    q.take_events();
    let gone: Op =
        serde_json::from_value(json!({"op": "item.delete", "item": "nope", "mode": "ripple"}))
            .unwrap();
    q.entries[0].form = vec![gone];
    q.reject("p1", CoreError::new("REFUSED", "no"), &p, rev, None)
        .unwrap();
    let dropped: Vec<String> = q
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Dropped { tx_id, .. } => Some(tx_id),
            _ => None,
        })
        .collect();
    assert_eq!(dropped, ["p1"]);
    let rows: Vec<(String, State)> = q.rows().into_iter().map(|r| (r.tx_id, r.state)).collect();
    assert_eq!(rows, [("p2".to_string(), State::Queued)]);
    assert!(q.bindings("p2").is_some(), "p2 is drawn");
}

/// A store with asset `a1` and clips `c1` [0, 4), `c2` [4, 8), `c3` [8, 12) on `t1`, and the
/// committed state the session holds.
struct Server {
    _tmp: tempfile::TempDir,
    store: Store,
    p: Project,
    rev: u64,
    a1: String,
    clips: Vec<String>,
}

fn clip(asset: &str, id: &str, at: i64, dur: i64) -> Op {
    ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: Rational::from_int(at),
        duration: Rational::from_int(dur),
        mode: InsertMode::Ripple,
        body: ItemBody::Clip {
            asset: asset.into(),
            source_in: Rational::from_int(0),
            speed: Rational::from_int(1),
        },
    }
    .into()
}

fn overwrite_trim(item: &str, by: i64) -> Op {
    serde_json::from_value(json!({"op": "item.trim", "item": item, "edge": "end",
        "delta": by.to_string(), "mode": "overwrite"}))
    .unwrap()
}

fn tx_json(tx_id: &str, ops: &[Op]) -> String {
    json!({"txId": tx_id, "author": "test", "branch": MAIN,
        "schemaVersion": fin_core::SCHEMA_VERSION, "ops": ops})
    .to_string()
}

impl Server {
    fn new() -> Server {
        let (store, p, rev, a1, tmp) = store();
        let mut s = Server {
            _tmp: tmp,
            store,
            p,
            rev,
            a1,
            clips: Vec::new(),
        };
        let a1 = s.a1.clone();
        let ops = [
            clip(&a1, "$c", 0, 4),
            clip(&a1, "$d", 4, 4),
            clip(&a1, "$e", 8, 4),
        ];
        let c = s.commit("other", "x02", ops.to_vec());
        s.clips = ["$c", "$d", "$e"].map(|k| c.bindings[k].clone()).to_vec();
        s.p = s.store.snapshot(MAIN).unwrap().1;
        s.rev = c.rev;
        s
    }

    fn commit(&mut self, author: &str, tx_id: &str, ops: Vec<Op>) -> CommittedTx {
        self.store
            .commit(Tx {
                tx_id: tx_id.into(),
                author: author.into(),
                branch: MAIN.into(),
                base_rev: self.store.head(MAIN),
                schema_version: fin_core::SCHEMA_VERSION,
                args_hash: None,
                via: None,
                seen_rev: None,
                stack: None,
                subject: None,
                ops,
            })
            .unwrap()
    }

    /// Applies `c` as the session does; returns the state before it.
    fn apply(&mut self, q: &mut Pending, c: &CommittedTx) -> Project {
        let a = fin_core::apply_committed(&self.p, &c.tx, &c.bindings).unwrap();
        let before = std::mem::replace(&mut self.p, a.project);
        self.rev = c.rev;
        q.committed(c, &a.inverse, &before, &self.p, self.rev, None);
        before
    }
}

/// #599 (4b): once the head is drawn as its exact prediction past a moved frame (its part of
/// the concat conflicts there, #585), its own record is checked against that prediction: it
/// predicted the record, so the rest continue from their drawn parts (no `replace_head`).
#[test]
fn own_record_checked_against_the_exact_prediction() {
    let mut s = Server::new();
    let (c2, c3) = (s.clips[1].clone(), s.clips[2].clone());
    let c = s.commit("other", "x03", vec![overwrite_trim(&c2, 1)]);
    s.apply(&mut Pending::default(), &c);
    let mut q = Pending::default();
    let moved: Op = serde_json::from_value(
        json!({"op": "item.move", "item": c2, "track": "t1", "at": "7", "mode": "overwrite"}),
    )
    .unwrap();
    q.propose(&tx_json("p1", &[moved]), &s.p, s.rev, None)
        .unwrap();
    let form = q.mark_sent("p1", &s.p, s.rev, None, None, None).unwrap();
    let c = s.commit("other", "f1", vec![overwrite_trim(&c2, -1)]);
    s.apply(&mut q, &c);
    let a1 = s.a1.clone();
    q.propose(&tx_json("p2", &[clip(&a1, "$d", 20, 1)]), &s.p, s.rev, None)
        .unwrap();
    let del: Op =
        serde_json::from_value(json!({"op": "item.delete", "item": c3, "mode": "ripple"})).unwrap();
    let c = s.commit("other", "f2", vec![del]);
    s.apply(&mut q, &c);
    assert!(q.prediction().is_some() && q.head_is_exact(), "drawn exact");
    let record = s.store.commit(form.tx).unwrap();
    let a = fin_core::apply_committed(&s.p, &record.tx, &record.bindings).unwrap();
    assert!(q.head_predicts(&record, &s.p, &a.project, None));
    q.take_events();
    s.apply(&mut q, &record);
    let ev = q.take_events();
    assert!(
        !ev.iter().any(|e| matches!(e, Event::Dropped { .. })),
        "{ev:?}"
    );
    let rows: Vec<(String, State)> = q.rows().into_iter().map(|r| (r.tx_id, r.state)).collect();
    assert_eq!(rows, [("p2".to_string(), State::Queued)]);
    assert!(q.bindings("p2").is_some(), "p2 is drawn");
}

/// The `because` of a drop past the answered head p1 (#599) judges the conflict the error's
/// message names (its first), not a later one of `details.conflicts`; past a refused p1, a
/// conflict against another author's record is not p1's.
#[test]
fn because_judges_the_first_conflict() {
    use fin_core::rebase::{Conflict, Conflicts};

    use crate::core::pending_resolve::follows_from;
    let error = |against: &[Option<&str>]| -> CoreError {
        let all = against.iter().enumerate().map(|(k, t)| {
            let mut c = Conflict::new("p2", k, "REMOVED", t.map(str::to_string));
            c.details = (k > 0).then(|| Box::new(json!({"item": "C1"})));
            c
        });
        Conflicts::new(all.collect()).unwrap().into()
    };
    let real = [("$c".to_string(), "C1".to_string())].into();
    let past = |committed: bool, against: &[Option<&str>]| {
        follows_from(&error(against), "p1", committed.then_some(&real))
    };
    assert!(!past(true, &[Some("f1"), Some("p1")]));
    assert!(!past(true, &[None, None]));
    assert!(past(true, &[Some("p1"), Some("f1")]));
    assert!(!past(false, &[Some("f1"), Some("p1")]));
    assert!(!past(false, &[Some("f1")]));
    assert!(past(false, &[Some("p1"), Some("f1")]));
    assert!(past(false, &[None, Some("f1")]));
}
