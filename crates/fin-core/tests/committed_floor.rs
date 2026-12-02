//! #637 (arch D39): the reader floor travels with a served record as in storage, as
//! `CommittedTx.minSchemaVersion`, omitted when it equals the version. A strict reader of the
//! same protocol that predates the key (no `deny_unknown_fields` on `CommittedTx` or `Project`)
//! still reads both a record and a served snapshot (`minModelSchemaVersion`).

use crate::common;

use std::collections::BTreeMap;

use common::*;
use fin_core::upgrade::{RECORD_FLOOR_KEY, SNAPSHOT_FLOOR_KEY};
use fin_core::{CommittedTx, Diff, Link, Project, Tx};
use serde::Deserialize;
use serde_json::{Value, json};

/// `CommittedTx` as a reader before #637 declares it.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OlderCommittedTx {
    rev: u64,
    tx: Tx,
    diff: Diff,
    bindings: BTreeMap<String, String>,
    #[serde(default)]
    link: Option<Box<Link>>,
}

fn committed(floor: Option<u32>) -> CommittedTx {
    CommittedTx {
        rev: 3,
        tx: tx(vec![]),
        diff: Diff::default(),
        bindings: BTreeMap::new(),
        link: None,
        min_schema_version: floor,
    }
}

#[test]
fn the_floor_is_omitted_when_none_and_round_trips_when_set() {
    let v = serde_json::to_value(committed(None)).unwrap();
    assert!(v.get(RECORD_FLOOR_KEY).is_none(), "{v}");
    let c = committed(Some(9));
    let v = serde_json::to_value(&c).unwrap();
    assert_eq!(v[RECORD_FLOOR_KEY], json!(9));
    assert_eq!(serde_json::from_value::<CommittedTx>(v).unwrap(), c);
}

#[test]
fn an_older_strict_reader_ignores_the_floor() {
    let v = serde_json::to_value(committed(Some(9))).unwrap();
    let old: OlderCommittedTx = serde_json::from_value(v).unwrap();
    assert_eq!((old.rev, old.tx, old.link), (3, tx(vec![]), None));
    // A key newer still is ignored by this reader too: the protocol number need not move.
    let mut v = serde_json::to_value(committed(None)).unwrap();
    v["laterKey"] = json!(1);
    assert_eq!(
        serde_json::from_value::<CommittedTx>(v).unwrap(),
        committed(None)
    );
}

#[test]
fn a_strict_project_reader_ignores_the_snapshot_floor() {
    let p = project();
    let mut v: Value = serde_json::to_value(&p).unwrap();
    v[SNAPSHOT_FLOOR_KEY] = json!(9);
    assert_eq!(serde_json::from_value::<Project>(v).unwrap(), p);
}

/// The floor served beside a record: one above this code is served as stored, so its stored
/// floor (omitted: breaking, as in storage); one at or below it is served decoded, a value of
/// this version, so the floor this code writes beside that version, whatever the record said.
#[test]
fn a_served_records_floor_describes_the_served_value() {
    use fin_core::SCHEMA_VERSION as S;
    use fin_core::upgrade::{floor_for, served_floor};
    assert_eq!(served_floor(S + 1, Some(S)), Some(S));
    assert_eq!(served_floor(S + 1, None), None, "omitted when equal");
    for (version, stored) in [(S, floor_for(S)), (S, None), (S - 1, None)] {
        assert_eq!(served_floor(version, stored), floor_for(S), "{version}");
    }
}
