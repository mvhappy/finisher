//! Arch D39 (#298, plan arch-schema9 Task 3), fifth review of batch 1: whether the state at a
//! seq is partial depends on the snapshot basis of that seq, not of the head. A head that
//! rests on a newer snapshot this Finisher reads in full is writable, while the state at a
//! lower seq, built from an older basis read in part, is not: nothing state-derived (a fork
//! snapshot, a `.fsnap`, a filled snapshot) is written of it unmarked.

mod additive_support;

use std::fs;

use additive_support::*;
use fin_core::{CoreError, Project};
use fin_store::{At, BranchCreate, SNAPSHOT_EVERY, Store};
use rusqlite::{Connection, params};
use serde_json::json;

/// Inserts `project` as `branch`'s DB snapshot at `seq` in server `name`'s database, one model
/// version up with this reader's floor (it reads in full).
fn plant_newer_snapshot(e: &Env, name: &str, branch: &str, seq: u64, project: &Project) {
    let s = e.open(name);
    let c = Connection::open(s.db_path()).unwrap();
    drop(s);
    let mut v = serde_json::to_value(project).unwrap();
    v["schemaVersion"] = json!(S + 1);
    v["minModelSchemaVersion"] = json!(S);
    c.execute(
        "INSERT INTO snapshots (branch, seq, json) VALUES (?1, ?2, ?3)",
        params![branch, seq as i64, v.to_string()],
    )
    .unwrap();
}

/// `main` 1 and 2 and `br` forked at 2 ([`forked_at_2`]), with own rows `3..=head` of this
/// version (each through `exported` in a segment of its own). Then `br`'s fork snapshot is
/// marked `partialSince` at a newer version (the state at 3 lacks `m2`) and a readable newer
/// snapshot at the head holds the full state. Returns `br` and `m2`.
fn unmarked_head_over_partial_fork(e: &Env, head: u64, exported: u64) -> (String, String) {
    let (br, at1, at2) = forked_at_2(e);
    let mut a = e.open("a");
    for seq in 3..=head {
        let c = tx_on(&a, &br, &format!("c{seq}"), vec![marker(seq * 10)]);
        a.commit(c).unwrap();
        if seq <= exported {
            export(&mut a);
        }
    }
    let full = a.snapshot(&br).unwrap().1;
    // Not closed: a close exports what is pending.
    drop(a);
    replace_snapshot(e, &br, 2, &fork_seed(&at1, S + 1));
    let s = e.open("a");
    Connection::open(s.db_path())
        .unwrap()
        .execute(
            "DELETE FROM snapshots WHERE branch = ?1 AND seq = ?2",
            params![br, head as i64],
        )
        .unwrap();
    drop(s);
    plant_newer_snapshot(e, "a", &br, head, &full);
    (br, added(&at1, &at2))
}

fn has(p: &Project, marker: &str) -> bool {
    markers(p).iter().any(|m| m == marker)
}

/// A branch made from `br` at `seq`.
fn fork(s: &mut Store, br: &str, seq: u64, name: &str) -> String {
    s.create_branch(BranchCreate {
        tx_id: format!("mk-{name}"),
        author: "test".into(),
        name: Some(name.into()),
        from: br.into(),
        at: Some(At::Seq(seq)),
        dry_run: false,
        args_hash: None,
    })
    .unwrap()
    .branch
    .id
}

/// Blocker N1: a branch made below an unmarked head, at a seq whose state is partial, is
/// partial from the parent's mark there (read-only), as a follower's import marks it; the
/// parent's head stays writable.
#[test]
fn a_fork_below_an_unmarked_head_is_partial_as_its_seq_is() {
    let e = env();
    let (br, m2) = unmarked_head_over_partial_fork(&e, 5, 0);
    let mut a = e.open("a");
    assert!(
        has(&a.snapshot(&br).unwrap().1, &m2),
        "the head reads in full"
    );
    let low = fork(&mut a, &br, 3, "low");
    assert!(!has(&a.snapshot(&low).unwrap().1, &m2));
    let err = a
        .commit(tx_on(&a, &low, "w1", vec![marker(90)]))
        .unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
    let top = fork(&mut a, &br, 6, "top");
    a.commit(tx_on(&a, &top, "w2", vec![marker(91)])).unwrap();
    a.commit(tx_on(&a, &br, "w3", vec![marker(92)])).unwrap();
    a.close().unwrap();
    let mut a = e.open("a");
    let err = a
        .commit(tx_on(&a, &low, "w4", vec![marker(93)]))
        .unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
}

/// Blocker N1: compaction below an unmarked head writes no `.fsnap` of a partial state there.
#[test]
fn compaction_writes_no_fsnap_of_a_partial_seq() {
    let e = env();
    let (br, _) = unmarked_head_over_partial_fork(&e, 5, 4);
    let mut a = e.open("a");
    let r = a.compact(true).unwrap();
    assert!(r.packs_written >= 1, "{r:?}");
    let dir = e.dir.join(".finisher").join("snapshots").join(&br);
    let written: Vec<String> = fs::read_dir(&dir)
        .map(|rd| {
            rd.filter_map(|d| d.ok()?.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        !written.iter().any(|n| n.starts_with("000000000004-")),
        "{written:?}"
    );
}

/// Blocker N1: a diff fill replaying from a partial fork snapshot writes no snapshot of that
/// partial state, though the head (on a newer snapshot read in full) is unmarked.
#[test]
fn a_diff_fill_writes_no_snapshot_of_a_partial_state() {
    let e = env();
    let head = SNAPSHOT_EVERY + 1;
    let (br, _) = unmarked_head_over_partial_fork(&e, head, 0);
    let a = e.open("a");
    let c = Connection::open(a.db_path()).unwrap();
    c.execute(
        "DELETE FROM snapshots WHERE branch = ?1 AND seq = ?2",
        params![br, SNAPSHOT_EVERY as i64],
    )
    .unwrap();
    c.execute(
        "UPDATE txs SET diff = 'null' WHERE branch = ?1 AND seq > 2",
        params![br],
    )
    .unwrap();
    c.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)",
        params![format!("diffsPending.{br}"), head.to_string()],
    )
    .unwrap();
    assert_eq!(a.ops_since(&br, 2).unwrap().len() as u64, head - 2);
    let plain: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM snapshots WHERE branch = ?1 AND seq = ?2
             AND json_extract(json, '$.partialSince') IS NULL",
            params![br, SNAPSHOT_EVERY as i64],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(plain, 0, "an unmarked snapshot of the partial state");
}

/// Blocker N1: a follower imports a `branch` record forking below its unmarked head, at a seq
/// whose state it reads in part there: the new branch's fork snapshot is marked.
#[test]
fn an_imported_fork_below_an_unmarked_head_is_marked() {
    let e = env();
    let (br, at1, at2) = forked_at_2(&e);
    let m2 = added(&at1, &at2);
    let mut a = e.open("a");
    for seq in 3..=4 {
        let c = tx_on(&a, &br, &format!("c{seq}"), vec![marker(seq * 10)]);
        a.commit(c).unwrap();
    }
    export(&mut a);
    let mut b = e.open("b");
    imported(&mut b);
    assert_eq!(b.head(&br), 4);
    let full = b.snapshot(&br).unwrap().1;
    let db = b.db_path().to_path_buf();
    b.close().unwrap();
    set_snapshot(&db, &br, 2, &fork_seed(&at1, S + 1));
    plant_newer_snapshot(&e, "b", &br, 4, &full);

    let low = fork(&mut a, &br, 3, "low");
    export(&mut a);
    let mut b = e.open("b");
    assert!(
        has(&b.snapshot(&br).unwrap().1, &m2),
        "the head reads in full"
    );
    imported(&mut b);
    assert!(!has(&b.snapshot(&low).unwrap().1, &m2));
    let err = b
        .commit(tx_on(&b, &low, "w1", vec![marker(90)]))
        .unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
}
