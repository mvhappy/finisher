//! Review of arch-schema9 batch 1, blocker 7: a folder snapshot of a newer model on the chain
//! is skew, never a state mismatch that would abandon a compaction manifest (arch D39).

use std::path::Path;

use fin_core::{Rational, SCHEMA_VERSION, Tx};
use serde_json::json;

use super::pack::snapshot_matches;
use crate::snapfile::{self, SnapHeader};
use crate::{MAIN, Store};

fn snap(store: &Store, model: u32, project: &fin_core::Project) -> snapfile::Snapshot {
    let header = SnapHeader {
        format_version: snapfile::FORMAT_VERSION,
        min_reader_version: snapfile::MIN_READER_VERSION,
        project_id: store.project_id().into(),
        branch: MAIN.into(),
        seq: 1,
        tx_hash: crate::db::hash_at(&store.conn, MAIN, 1).unwrap().unwrap(),
        model_schema_version: model,
        min_model_schema_version: (model > SCHEMA_VERSION).then_some(SCHEMA_VERSION),
        writer_id: "w".into(),
        epoch: 1,
        genesis_hash: store.genesis_hash(),
    };
    let (bytes, _) = snapfile::encode(&header, project);
    snapfile::decode(&bytes).unwrap()
}

#[test]
fn a_newer_snapshot_on_the_chain_is_not_a_mismatch() {
    let tmp = tempfile::tempdir().unwrap();
    let mut s = Store::create(
        &tmp.path().join("data"),
        &tmp.path().join("p"),
        "Demo",
        Rational::from_int(30),
        None,
    )
    .unwrap();
    let op = serde_json::from_value(json!({ "op": "marker.add", "id": "$m", "timeline": "tl1",
                                            "at": "1", "label": "m" }))
    .unwrap();
    s.commit(Tx {
        tx_id: "t1".into(),
        author: "test".into(),
        branch: MAIN.into(),
        base_rev: 0,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![op],
    })
    .unwrap();
    let (_, at1) = s.snapshot(MAIN).unwrap();
    let mut other = at1.clone();
    other.name = "something else".into();
    let path = Path::new("x.fsnap");
    // A newer body this Finisher cannot judge: kept.
    let newer = snap(&s, SCHEMA_VERSION + 1, &other);
    assert_eq!(snapshot_matches(&s, MAIN, path, &newer).unwrap(), Ok(()));
    // At this version, a body that is not the state is still a mismatch, and the state is not.
    let wrong = snap(&s, SCHEMA_VERSION, &other);
    assert!(snapshot_matches(&s, MAIN, path, &wrong).unwrap().is_err());
    let right = snap(&s, SCHEMA_VERSION, &at1);
    assert_eq!(snapshot_matches(&s, MAIN, path, &right).unwrap(), Ok(()));
}
