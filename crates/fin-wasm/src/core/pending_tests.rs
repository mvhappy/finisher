//! Unit tests of the pending queue's internals (#321, #586): states the public API cannot reach.

use fin_core::{AssetAdd, CoreError, InsertMode, ItemBody, ItemInsert, Op, Project, Rational, Tx};
use fin_store::{MAIN, Store};
use serde_json::json;

use crate::core::pending::{Event, Pending, State};

/// A project with asset `a1` (its id returned) on a fresh store, at its head rev.
fn project() -> (Project, u64, String, tempfile::TempDir) {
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
        "/media/a.mov",
        Rational::from_int(60),
        Some(fin_core::VideoInfo::coded(64, 64, Rational::from_int(30))),
        None,
        "fp",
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
            ops: vec![asset.into()],
        })
        .unwrap();
    let (rev, p) = store.snapshot(MAIN).unwrap();
    (p, rev, c.bindings["$a"].clone(), tmp)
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
    q.mark_sent("p1", &p, rev, None, None).unwrap();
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
