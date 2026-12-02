//! Arch D39 (#298, plan arch-schema9 Task 3), fifth review of batch 1: whether the state at a
//! seq is partial depends on the snapshot basis of that seq, not of the head. A head that
//! rests on a newer snapshot this Finisher reads in full is writable, while the state at a
//! lower seq, built from an older basis read in part, is not: nothing state-derived (a fork
//! snapshot, a `.fsnap`, a filled snapshot) is written of it unmarked.

use crate::additive_support;

use std::fs;
use std::path::PathBuf;

use additive_support::*;
use fin_core::{CoreError, Project};
use fin_store::{At, BranchCreate, MAIN, SNAPSHOT_EVERY, Store};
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

/// `main` 1 and 2 and `br` forked at 2 ([`forked_at_2`]; its own `branch` record at 3), with
/// own rows `4..=head` of this version (each through `exported` in a segment of its own). Then
/// `br`'s fork snapshot is marked `partialSince` at a newer version (the state at 3 lacks
/// `m2`) and a readable newer snapshot at the head holds the full state. Returns `br` and `m2`.
fn unmarked_head_over_partial_fork(e: &Env, head: u64, exported: u64) -> (String, String) {
    let (br, at1, at2) = forked_at_2(e);
    let mut a = e.open("a");
    for seq in 4..=head {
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
    // `low`'s `branch` record is on its own log: `br`'s head is still 5.
    let top = fork(&mut a, &br, 5, "top");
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
/// `br`'s segments are 3..=4 (its `branch` record and first edit) and 5, packed up to 5.
#[test]
fn compaction_writes_no_fsnap_of_a_partial_seq() {
    let e = env();
    let (br, _) = unmarked_head_over_partial_fork(&e, 6, 5);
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
        !written.iter().any(|n| n.starts_with("000000000005-")),
        "{written:?}"
    );
}

/// #577: the seed supersede writes no `.fsnap` of a partial state either: a differing
/// snapshot below a partial exported head is left, and nothing is written for it.
#[test]
fn the_seed_supersede_writes_no_fsnap_of_a_partial_seq() {
    let e = env();
    let (br, _) = unmarked_head_over_partial_fork(&e, 5, 4);
    let mut a = e.open("a");
    let hash: String = Connection::open(a.db_path())
        .unwrap()
        .query_row(
            "SELECT tx_hash FROM txs WHERE branch = ?1 AND seq = 4",
            params![br],
            |r| r.get(0),
        )
        .unwrap();
    let mut at = a.project_at(&br, 4).unwrap();
    at.name = "Wrong".into();
    let genesis = fin_store::project_file::genesis_hash(
        &fin_store::read_project_file(&e.dir)
            .unwrap()
            .genesis
            .unwrap(),
    );
    let header = fin_store::snapfile::SnapHeader {
        format_version: fin_store::snapfile::FORMAT_VERSION,
        min_reader_version: fin_store::snapfile::MIN_READER_VERSION,
        project_id: a.project_id().to_string(),
        branch: br.clone(),
        seq: 4,
        tx_hash: hash,
        model_schema_version: at.schema_version,
        min_model_schema_version: None,
        writer_id: "x".into(),
        epoch: 1,
        genesis_hash: genesis,
    };
    let (bytes, h) = fin_store::snapfile::encode(&header, &at);
    let name = fin_store::names::SnapName::new(4, fin_store::names::hash12(&h).unwrap())
        .unwrap()
        .to_string();
    let dir = e.dir.join(".finisher").join("snapshots").join(&br);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(&name), bytes).unwrap();
    // Not forced: phase 1 is not due, the supersede is.
    a.compact(false).unwrap();
    let names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|d| d.ok()?.file_name().into_string().ok())
        .collect();
    assert_eq!(names, vec![name]);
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
    for seq in 4..=5 {
        let c = tx_on(&a, &br, &format!("c{seq}"), vec![marker(seq * 10)]);
        a.commit(c).unwrap();
    }
    export(&mut a);
    let mut b = e.open("b");
    imported(&mut b);
    assert_eq!(b.head(&br), 5);
    let full = b.snapshot(&br).unwrap().1;
    let db = b.db_path().to_path_buf();
    b.close().unwrap();
    set_snapshot(&db, &br, 2, &fork_seed(&at1, S + 1));
    plant_newer_snapshot(&e, "b", &br, 5, &full);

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

/// Review of batch 1: `br`'s DB row at `head` (from [`unmarked_head_over_partial_fork`]) set
/// to `project` with `version`'s `schemaVersion` and this reader's floor; returns the database.
fn set_head_row(e: &Env, br: &str, head: u64, project: &Project, version: u32) -> PathBuf {
    let s = e.open("a");
    let db = s.db_path().to_path_buf();
    drop(s);
    let mut v = serde_json::to_value(project).unwrap();
    v["schemaVersion"] = json!(version);
    if version > S {
        v["minModelSchemaVersion"] = json!(S);
    }
    set_snapshot(&db, br, head, &v);
    db
}

/// Review of batch 1: a diff fill keeps the seed's own snapshot when the state it replays is
/// partial, though the two hold the same project. Dropping it would move the branch's cold
/// basis onto the marked fork snapshot, and the head, unmarked on the seed's row, would turn
/// read-only.
#[test]
fn a_diff_fill_keeps_a_seed_row_over_a_partial_replay() {
    let e = env();
    let head = 5;
    let (br, m2) = unmarked_head_over_partial_fork(&e, head, 0);
    let a = e.open("a");
    let mut lacking = a.snapshot(&br).unwrap().1;
    drop(a);
    lacking.timelines[0].markers.retain(|m| m.id != m2);
    let db = set_head_row(&e, &br, head, &lacking, S + 1);
    let c = Connection::open(&db).unwrap();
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
    let mut a = e.open("a");
    assert_eq!(a.ops_since(&br, 2).unwrap().len() as u64, head - 2);
    let kept: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM snapshots WHERE branch = ?1 AND seq = ?2",
            params![br, head as i64],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(kept, 1, "the seed's row was dropped");
    // Settled by a partial replay, not compared (#577 O2): recorded, so the supersede writes
    // nothing on it.
    let partial: Option<String> = c
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            params![format!("seedPartial.{br}")],
            |r| r.get(0),
        )
        .ok();
    assert_eq!(partial, Some(head.to_string()));
    a.commit(tx_on(&a, &br, "w1", vec![marker(90)])).unwrap();
}

/// Review of batch 1: a warm head resting on a plain row sees that row deleted by another
/// connection (a diff fill dropping a seed's row) while an unplain row lies below it: a cold
/// read starts from the marked fork snapshot, and so does the warm head.
#[test]
fn a_warm_head_sees_its_plain_row_deleted_over_a_marked_one() {
    let e = env();
    let head = 5;
    let (br, m2) = unmarked_head_over_partial_fork(&e, head, 0);
    let a = e.open("a");
    let full = a.snapshot(&br).unwrap().1;
    drop(a);
    let db = set_head_row(&e, &br, head, &full, S);
    let mut a = e.open("a");
    assert!(
        has(&a.snapshot(&br).unwrap().1, &m2),
        "the head reads in full"
    );
    Connection::open(&db)
        .unwrap()
        .execute(
            "DELETE FROM snapshots WHERE branch = ?1 AND seq = ?2",
            params![br, head as i64],
        )
        .unwrap();
    assert!(!has(&a.snapshot(&br).unwrap().1, &m2));
    let err = a
        .commit(tx_on(&a, &br, "w1", vec![marker(90)]))
        .unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
}

/// Review of batch 1: recovery onto a branch that is partial from a lower seq than the fork
/// is a problem of that group (`NEWER_FORMAT {class: "additive"}`), listed before and
/// reported by the create; the other groups are recovered.
#[test]
fn recovery_onto_a_partial_branch_is_a_problem_of_its_group() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let made = branch_record(2, &tip, "br1", 1, &tip);
    plant(&e, &b, &seg1, 2, std::slice::from_ref(&made));
    let r2 = record_on("br1", 2, &tip, true, true);
    let r3 = record_on("br1", 3, &hash(&r2), false, false);
    let r3_hash = hash(&r3);
    plant_child(&e, &b, "br1", &made, 2, &[r2, r3]);
    imported(&mut b);
    assert_eq!(b.head("br1"), 3);
    quarantined(&b, &record_on("br1", 4, &r3_hash, false, false));
    quarantined(&b, &record(3, &hash(&made), false, false));
    let groups = b.recover_groups().unwrap();
    assert_eq!(groups.len(), 2, "{groups:?}");
    let on_br1 = groups.iter().find(|g| g.branch == "br1").unwrap();
    let on_main = groups.iter().find(|g| g.branch == MAIN).unwrap();
    assert!(on_main.recoverable, "{:?}", on_main.problems);
    assert!(!on_br1.recoverable);
    let p = &on_br1.problems[0];
    assert_eq!(p.reason, "NEWER_FORMAT", "{p:?}");
    let details = p.details.as_deref().unwrap();
    assert_eq!(details["class"], "additive");
    assert_eq!(details["sinceSeq"], 2);
    assert_eq!(details["schemaVersion"], S + 1);
    let r = b
        .recover(fin_store::RecoverReq {
            tx_id: "rec".into(),
            author: "rec".into(),
            create: Some(fin_store::RecoverSel::All),
            import_dir: None,
            dismiss: None,
            dry_run: false,
        })
        .unwrap();
    assert_eq!(r.created.len(), 1, "{r:?}");
    let left = b.recover_groups().unwrap();
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0].branch, "br1");
    assert_eq!(left[0].problems[0].reason, "NEWER_FORMAT");
}
