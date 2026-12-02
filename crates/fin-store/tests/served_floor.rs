//! #637 (arch D39): the reader floor travels with the data on the wire as in storage:
//! `minSchemaVersion` on each served record and `minModelSchemaVersion` in a served snapshot,
//! omitted when equal to the version, so an older client tells an additive step from a
//! breaking one.

use crate::additive_support;

use additive_support::*;
use fin_core::upgrade::{RECORD_FLOOR_KEY, SNAPSHOT_FLOOR_KEY, floor_for};
use fin_core::{Project, SCHEMA_VERSION};
use fin_store::{MAIN, SNAPSHOT_EVERY, served_project};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

/// The floor each served value names (`None`: omitted).
fn floors(v: &Value) -> Vec<Option<Value>> {
    (v.as_array().unwrap().iter())
        .map(|r| r.get(RECORD_FLOOR_KEY).cloned())
        .collect()
}

/// A record one version down, written before the floor existed (none: its version).
fn older_record(seq: u64, parent: &str) -> Vec<u8> {
    let mut v: Value = serde_json::from_slice(&record(seq, parent, false, false)).unwrap();
    v.as_object_mut().unwrap().remove(RECORD_FLOOR_KEY);
    v["schemaVersion"] = json!(S - 1);
    v["intent"]["schemaVersion"] = json!(S - 1);
    serde_json::to_vec(&v).unwrap()
}

/// Every read surface and the follow stream serve each record's floor as storage writes it: a
/// newer additive record (one version up, floor this version) is served as stored, with its
/// floor; this version's own with this version's floor (`floor_for`); and an older record
/// with no floor is served decoded at this version, so with this version's floor too, never
/// its stored "none" (which would name this version and read as breaking to an older client).
/// A local commit's echo carries the floor it stored. The omitted case (a floor equal to the
/// version) is `committed_floor.rs`'s `served_floor` test: no record this code serves has it
/// while this version follows an additive step.
#[test]
fn served_records_carry_their_stored_floor() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let newer = record(2, &tip, true, false);
    let older = older_record(3, &hash(&newer));
    plant(&e, &b, &seg1, 2, &[newer, older]);
    let own = floor_for(SCHEMA_VERSION).map(|f| json!(f));
    let want = vec![own.clone(), Some(json!(S)), own.clone()];

    let r = b.import().unwrap();
    assert!(!r.newer && r.error.is_none(), "{r:?}");
    assert_eq!(floors(&serde_json::to_value(&r.applied).unwrap()), want);
    let (_, since) = b.ops_since_at(MAIN, 0).unwrap();
    assert_eq!(floors(&serde_json::to_value(&since).unwrap()), want);
    let (_, page) = b.ops_page_at(MAIN, 0, 10).unwrap();
    assert_eq!(floors(&serde_json::to_value(&page).unwrap()), want);
    let log = serde_json::to_value(b.log(MAIN, None, 10).unwrap()).unwrap();
    assert_eq!(floors(&log["records"]), want);
    let since = b.ops_since(MAIN, 0).unwrap();
    assert_eq!(floors(&serde_json::to_value(&since).unwrap()), want);
    assert_eq!(since[2].tx.schema_version, S, "served at this version");
    for (id, floor) in [("t1", &want[0]), ("fmain2", &want[1]), ("fmain3", &want[2])] {
        let fin_store::TxStatus::Committed(c) = b.tx_status(id).unwrap() else {
            panic!("{id} not committed");
        };
        let v = serde_json::to_value(&c).unwrap();
        assert_eq!(v.get(RECORD_FLOOR_KEY), floor.as_ref(), "{id}");
    }

    let c = b.commit(tx(&b, "b1", vec![marker(900)])).unwrap();
    assert_eq!(c.min_schema_version, floor_for(SCHEMA_VERSION));
    let (_, since) = b.ops_since_at(MAIN, 3).unwrap();
    assert_eq!(since[0].min_schema_version, c.min_schema_version);
}

/// `main`'s latest DB snapshot row as stored.
fn latest_row(s: &fin_store::Store) -> (u64, Value) {
    let (seq, json): (i64, String) = Connection::open(s.db_path())
        .unwrap()
        .query_row(
            "SELECT seq, json FROM snapshots WHERE branch = ?1 ORDER BY seq DESC LIMIT 1",
            params![MAIN],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    (seq as u64, serde_json::from_str(&json).unwrap())
}

/// `snapshot.get` serves the project through the one helper that marks the stored row: it
/// carries `minModelSchemaVersion` exactly when the row does, and is the row's JSON.
#[test]
fn a_served_snapshot_carries_the_floor_its_row_does() {
    let e = env();
    let (mut a, _b) = pair(&e);
    for n in 1..=SNAPSHOT_EVERY {
        a.commit(tx(&a, &format!("t{n}"), vec![marker(n)])).unwrap();
    }
    let (rev, project) = a.snapshot(MAIN).unwrap();
    let (seq, row) = latest_row(&a);
    assert_eq!(seq, rev, "a row at the head");
    let served = served_project(&project).unwrap();
    assert_eq!(served, row);
    assert_eq!(
        served.get(SNAPSHOT_FLOOR_KEY),
        floor_for(SCHEMA_VERSION).map(|f| json!(f)).as_ref()
    );

    // A project whose floor equals its version: the key omitted, its own JSON.
    let older = Project {
        schema_version: SCHEMA_VERSION - 1,
        ..project
    };
    assert_eq!(floor_for(older.schema_version), None);
    assert_eq!(
        served_project(&older).unwrap(),
        serde_json::to_value(&older).unwrap()
    );
}
