//! Arch D39, #637: a derived table an additive DB step adds stays right while an older binary
//! writes. The older binary (here: this code without the table registered) opens the database,
//! its floor allows it, and commits; the step's triggers mark the table, and the newer binary's
//! next open rebuilds it from the log before serving.

mod integration_support;

use std::path::Path;

use fin_store::{AdditiveDerived, StoreError};
use integration_support::{asset, commit, env};
use rusqlite::Connection;

/// The test's additive table: how many records the log holds.
const COUNT: AdditiveDerived = AdditiveDerived {
    table: "test_tx_count",
    sources: &["txs"],
    rebuild: count,
};

fn count(c: &Connection) -> Result<(), StoreError> {
    c.execute_batch(
        "DELETE FROM test_tx_count; INSERT INTO test_tx_count SELECT COUNT(*) FROM txs;",
    )?;
    Ok(())
}

/// What an additive step's migration does: the table, and the triggers that keep it marked.
fn add_step(db: &Path) {
    let c = Connection::open(db).unwrap();
    c.execute_batch("CREATE TABLE test_tx_count (n INTEGER NOT NULL)")
        .unwrap();
    fin_store::install_derived_for_test(&c, &COUNT).unwrap();
}

/// `(the table's count, the log's count, whether the table is marked)`.
fn state(db: &Path) -> (Option<i64>, i64, bool) {
    let c = Connection::open(db).unwrap();
    let n = c
        .query_row("SELECT n FROM test_tx_count", [], |r| r.get(0))
        .ok();
    let txs = c
        .query_row("SELECT COUNT(*) FROM txs", [], |r| r.get(0))
        .unwrap();
    let marked = c
        .query_row(
            "SELECT COUNT(*) FROM derived_stale WHERE name = 'test_tx_count'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
        > 0;
    (n, txs, marked)
}

#[test]
fn an_older_writer_marks_the_table_and_the_newer_open_rebuilds_it() {
    let e = env();
    let mut s = e.create("a");
    commit(&mut s, "t1", vec![asset("/m/a.mov")]);
    let db = s.db_path().to_path_buf();
    drop(s);
    add_step(&db);
    let (n, _, marked) = state(&db);
    assert_eq!((n, marked), (None, true), "the step leaves it to be filled");

    // The newer binary opens: fills it from the log, clears the mark.
    fin_store::set_additive_derived_for_test(vec![COUNT]);
    drop(e.open("a"));
    let (n, txs, marked) = state(&db);
    assert_eq!((n, marked), (Some(txs), false));

    // An older binary (one that does not know the table) opens and writes.
    fin_store::set_additive_derived_for_test(vec![]);
    let mut s = e.open("a");
    commit(&mut s, "t2", vec![asset("/m/b.mov")]);
    drop(s);
    let (n, txs_after, marked) = state(&db);
    assert_eq!(txs_after, txs + 1);
    assert_eq!((n, marked), (Some(txs), true), "stale, and marked so");

    // The newer binary reopens: rebuilt before it serves.
    fin_store::set_additive_derived_for_test(vec![COUNT]);
    drop(e.open("a"));
    assert_eq!(state(&db), (Some(txs_after), txs_after, false));
}

/// An update (an older binary's export marks) and a delete (its rewind) mark the table too,
/// whatever code makes them.
#[test]
fn every_change_to_a_source_marks_it() {
    let e = env();
    let mut s = e.create("a");
    commit(&mut s, "t1", vec![asset("/m/a.mov")]);
    let db = s.db_path().to_path_buf();
    drop(s);
    add_step(&db);
    fin_store::set_additive_derived_for_test(vec![COUNT]);
    drop(e.open("a"));
    assert!(!state(&db).2);
    let mut c = Connection::open(&db).unwrap();
    // An insert: the commit in the test above.
    for change in [
        "UPDATE txs SET exported = exported",
        "DELETE FROM txs WHERE tx_id = 't1'",
    ] {
        // Each in a transaction rolled back, so the project's log stays whole.
        let txn = c.transaction().unwrap();
        txn.execute_batch(change).unwrap();
        let marked: i64 = txn
            .query_row("SELECT COUNT(*) FROM derived_stale", [], |r| r.get(0))
            .unwrap();
        assert_eq!(marked, 1, "{change}");
        txn.rollback().unwrap();
    }
}
