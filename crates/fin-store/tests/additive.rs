//! Arch D39 (#298, plan arch-schema9 Task 3): a store keeps reading a branch whose records come
//! from one model version up when their floor is this one. A record that used nothing this
//! Finisher does not know leaves the branch writable (owner decision 2026-11-23); one that
//! did makes the branch partial from its seq: still followed and read, never written to
//! (`NEWER_FORMAT` `class: "additive"`), and nothing state-derived is written past it.
//!
//! The values are synthetic (`schemaVersion = SCHEMA_VERSION + 1`, floor `SCHEMA_VERSION`), so
//! they stay one step above whatever the current version is; 9 → 10 (#316) is the first real
//! additive step (at 10 this code wrote the floor 9 beside its version), and the breaking
//! 10 → 11 (#724) raised the floor to the version, so at 11 it writes none.

use crate::additive_support;

use std::fs;

use additive_support::*;
use fin_core::CoreError;
use fin_store::{BranchCreate, MAIN, MergeReq, ReadOnlyReason, SNAPSHOT_EVERY, db_path};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

/// Plan step 3.2: a follower imports a newer record holding an op and a key it does not know,
/// keeps following the records after it (past a snapshot boundary), applies what it knows, and
/// is read-only `NEWER_FORMAT {class: "additive"}` from that seq, also after a reopen. It writes
/// no snapshot at or after that seq, and keeps the record's bytes exactly.
#[test]
fn a_partial_branch_is_followed_and_never_written() {
    let e = env();
    let (mut a, mut b) = pair(&e);
    a.commit(tx(&a, "t1", vec![marker(1)])).unwrap();
    export(&mut a);
    let (seg1, tip) = first_segment(&e.dir);
    let newer = record(2, &tip, true, true);
    let seg2 = plant(&e, &b, &seg1, 2, std::slice::from_ref(&newer));
    let later = chain(3, &hash(&newer), SNAPSHOT_EVERY);
    plant(&e, &b, &seg2, 3, &later);

    let r = b.import().unwrap();
    assert!(!r.newer, "{r:?}");
    assert_eq!(r.error, None);
    assert_eq!(b.head(MAIN), SNAPSHOT_EVERY + 2);
    let (_, state) = b.snapshot(MAIN).unwrap();
    let ids = markers(&state);
    assert!(
        ids.contains(&"m2".to_string()),
        "the known op applied: {ids:?}"
    );
    assert!(ids.contains(&format!("m{}", SNAPSHOT_EVERY + 2)), "{ids:?}");
    assert_eq!(
        record_bytes(&b, 2),
        newer,
        "the stored bytes are the folder's"
    );
    assert!(
        snapshot_seqs(&b).iter().all(|s| *s < 2),
        "no snapshot of a partial state: {:?}",
        snapshot_seqs(&b)
    );
    assert_eq!(
        b.read_only(),
        None,
        "the project is not newer: one branch is partial"
    );
    let warning = b
        .status()
        .warnings
        .into_iter()
        .find(|w| w.code == "NEWER_FORMAT");
    assert_eq!(warning.unwrap().details.unwrap()["sinceSeq"], 2);
    let err = b.commit(tx(&b, "b1", vec![marker(900)])).unwrap_err();
    assert_update_needed(CoreError::from(err), 2);

    // Derived again at open.
    b.close().unwrap();
    let mut b = e.open("b");
    assert_eq!(b.snapshot(MAIN).unwrap().1, state);
    let err = b.commit(tx(&b, "b2", vec![marker(901)])).unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
}

/// Plan step 3.3: after a newer record that uses nothing this Finisher does not know, the
/// branch is not partial and a local commit at this version succeeds.
#[test]
fn a_newer_record_with_nothing_unknown_leaves_the_branch_writable() {
    let e = env();
    let (mut a, mut b) = pair(&e);
    a.commit(tx(&a, "t1", vec![marker(1)])).unwrap();
    export(&mut a);
    let (seg1, tip) = first_segment(&e.dir);
    plant(&e, &b, &seg1, 2, &[record(2, &tip, true, false)]);
    let r = b.import().unwrap();
    assert!(!r.newer && r.error.is_none(), "{r:?}");
    assert_eq!(b.head(MAIN), 2);
    assert!(b.status().warnings.iter().all(|w| w.code != "NEWER_FORMAT"));
    b.commit(tx(&b, "b1", vec![marker(3)])).unwrap();
    let mine: Value = serde_json::from_slice(&record_bytes(&b, 3)).unwrap();
    assert_eq!(
        mine["schemaVersion"], S,
        "older code writes at its own version"
    );
    // With its own floor: omitted while it equals the version (11, #724).
    assert_eq!(
        mine.get("minSchemaVersion").and_then(Value::as_u64),
        fin_core::upgrade::floor_for(S).map(u64::from),
        "with its own floor"
    );
}

/// Plan step 3.4 (store half): a newer DB snapshot with a field this Finisher does not know is
/// opened, and the branch is partial from its seq; one with an unknown enum member is passed
/// over and the state is rebuilt by replay, writable.
#[test]
fn newer_db_snapshots_are_read_leniently_or_passed_over() {
    let e = env();
    let (mut a, b) = pair(&e);
    drop(b);
    for n in 1..=3 {
        a.commit(tx(&a, &format!("t{n}"), vec![marker(n)])).unwrap();
    }
    let (_, state) = a.snapshot(MAIN).unwrap();
    let at2 = a.project_at(MAIN, 2).unwrap();
    let id = a.project_id().to_string();
    a.close().unwrap();

    // An unknown enum member: passed over, the records replay from the snapshot before it.
    let a = e.open("a");
    plant_db_snapshot(&a, 2, &at2, |v| {
        v["timelines"][0]["tracks"][0]["kind"] = json!("hologram");
    });
    drop(a);
    let mut a = e.open("a");
    assert_eq!(a.snapshot(MAIN).unwrap().1, state);
    a.commit(tx(&a, "t4", vec![marker(4)])).unwrap();
    let (_, state) = a.snapshot(MAIN).unwrap();
    a.close().unwrap();

    // An unknown field: read, and the branch is partial from its seq.
    let c = Connection::open(db_path(&e.data("a"), &id)).unwrap();
    c.execute("DELETE FROM snapshots WHERE seq = 2", [])
        .unwrap();
    drop(c);
    let a = e.open("a");
    plant_db_snapshot(&a, 2, &at2, |v| v["novel"] = json!({ "x": 1 }));
    drop(a);
    let mut a = e.open("a");
    assert_eq!(a.snapshot(MAIN).unwrap().1, state);
    let err = a.commit(tx(&a, "t5", vec![marker(5)])).unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
}

// ---------------------------------------------------------------------------------------------
// Review of batch 1 (Codex, 2026-11-23): blockers 2 to 8.

/// Blocker 2: a branch whose `branch` record forks from a partial state is partial from the
/// parent's mark (its fork snapshot says so), also cold after a reopen.
#[test]
fn a_branch_forked_from_a_partial_state_is_partial() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let newer = record(2, &tip, true, true);
    let seg2 = plant(&e, &b, &seg1, 2, std::slice::from_ref(&newer));
    let made = branch_record(3, &hash(&newer), "br1", 2, &hash(&newer));
    plant(&e, &b, &seg2, 3, std::slice::from_ref(&made));
    imported(&mut b);
    assert_eq!(b.head("br1"), 2);
    let fork: Value = Connection::open(b.db_path())
        .unwrap()
        .query_row(
            "SELECT json FROM snapshots WHERE branch = 'br1' AND seq = 2",
            [],
            |r| r.get::<_, String>(0),
        )
        .map(|j| serde_json::from_str(&j).unwrap())
        .unwrap();
    assert_eq!(
        fork["partialSince"],
        json!({ "seq": 2, "schemaVersion": S + 1 })
    );
    let err = b
        .commit(tx_on(&b, "br1", "c1", vec![marker(50)]))
        .unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
    b.close().unwrap();
    let mut b = e.open("b");
    assert_eq!(b.head("br1"), 2);
    let err = b
        .commit(tx_on(&b, "br1", "c2", vec![marker(51)]))
        .unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
    // A branch made here from the partial state is refused up front too.
    let err = b
        .create_branch(BranchCreate {
            tx_id: "mk".into(),
            author: "test".into(),
            name: Some("mine".into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
}

/// Blocker 3: renaming or archiving a partial branch, and a commit to it whose op would fail,
/// are `NEWER_FORMAT` before anything is applied; `main` stays writable.
#[test]
fn every_write_to_a_partial_branch_is_refused_up_front() {
    let e = env();
    let mut b = partial_child(&e);
    assert_update_needed(rename(&mut b, "br1", "other").unwrap_err(), 2);
    let gone = serde_json::from_value(json!({ "op": "marker.remove", "marker": "m999" })).unwrap();
    let err = b.commit(tx_on(&b, "br1", "c1", vec![gone])).unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
    b.commit(tx(&b, "c2", vec![marker(60)])).unwrap();
}

/// Blocker 4: a newer DB snapshot that appears under a warm store (another connection) at
/// the head it has cached still makes the branch partial there.
#[test]
fn a_newer_db_snapshot_reaches_a_warm_store() {
    let e = env();
    let (mut a, b) = pair(&e);
    drop(b);
    for n in 1..=2 {
        a.commit(tx(&a, &format!("t{n}"), vec![marker(n)])).unwrap();
    }
    let at2 = a.project_at(MAIN, 2).unwrap();
    assert_eq!(a.head(MAIN), 2);
    plant_db_snapshot(&a, 2, &at2, |v| v["novel"] = json!({ "x": 1 }));
    let err = a.commit(tx(&a, "t3", vec![marker(3)])).unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
    assert!(a.status().warnings.iter().any(|w| w.code == "NEWER_FORMAT"));
}

/// Blocker 5: a newer record whose ops all decode but one does not apply is kept, its branch
/// is partial from it, and the import goes on; the project is not newer.
#[test]
fn an_op_that_does_not_apply_marks_the_branch_and_import_goes_on() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let mut v: Value = serde_json::from_slice(&record(2, &tip, true, false)).unwrap();
    let gone = json!({ "op": "marker.remove", "marker": "m999" });
    for ptr in ["/intent/ops", "/resolved"] {
        v.pointer_mut(ptr)
            .unwrap()
            .as_array_mut()
            .unwrap()
            .push(gone.clone());
    }
    let rec2 = serde_json::to_vec(&v).unwrap();
    let seg2 = plant(&e, &b, &seg1, 2, std::slice::from_ref(&rec2));
    plant(&e, &b, &seg2, 3, &chain(3, &hash(&rec2), 2));
    imported(&mut b);
    assert_eq!(b.head(MAIN), 4);
    assert_eq!(b.read_only(), None);
    let err = b.commit(tx(&b, "c1", vec![marker(70)])).unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
    b.close().unwrap();
    let mut b = e.open("b");
    let err = b.commit(tx(&b, "c2", vec![marker(71)])).unwrap_err();
    assert_update_needed(CoreError::from(err), 2);
}

/// Blocker 5: a record that stops the branch keeps its versions, floor and class in the
/// report.
#[test]
fn a_breaking_record_is_reported_with_its_versions() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let mut v: Value = serde_json::from_slice(&record(2, &tip, true, false)).unwrap();
    v["minSchemaVersion"] = json!(S + 1);
    let seg2 = plant(&e, &b, &seg1, 2, &[serde_json::to_vec(&v).unwrap()]);
    let r = b.import().unwrap();
    assert!(r.newer);
    let why = r.newer_error.expect("the refusal is kept");
    assert_eq!(why.code, "NEWER_FORMAT");
    assert_eq!(why.details["class"], "breaking");
    assert_eq!(why.details["schemaVersion"], S + 1);
    assert_eq!(why.details["minSchemaVersion"], S + 1);
    assert_eq!(why.details["supported"], S);
    assert_eq!(why.details["seq"], 2);
    assert_eq!(why.details["segment"], seg2.hash);
}

/// Blocker 6: a project created by an additive writer (its file one model version up, with
/// this Finisher's floor) opens writable; without the floor it is newer. The file this code
/// writes carries its own floor, omitted while it equals the version (9 at 10 after the additive
/// 9 → 10, #316; none at 11 after the breaking 10 → 11, #724).
#[test]
fn a_project_made_by_an_additive_writer_opens_writable() {
    let e = env();
    let (a, b) = pair(&e);
    drop(b);
    a.close().unwrap();
    let path = fin_store::project_file(&e.dir);
    let mut file: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        file.get("minSchemaVersion").and_then(Value::as_u64),
        fin_core::upgrade::floor_for(S).map(u64::from),
        "{file}"
    );
    file["schemaVersion"] = json!(S + 1);
    file["minSchemaVersion"] = json!(S);
    fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    let mut c = e.open("c");
    assert_ne!(c.read_only(), Some(ReadOnlyReason::NewerFormat));
    c.commit(tx(&c, "c1", vec![marker(1)])).unwrap();
    c.close().unwrap();

    file.as_object_mut().unwrap().remove("minSchemaVersion");
    fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    let d = e.open("d");
    assert_eq!(d.read_only(), Some(ReadOnlyReason::NewerFormat));
}

/// Blocker 7: a newer row whose stored diff names a change kind this Finisher does not know
/// is read: the entries it cannot decode are left out, never `INVALID_FORMAT`.
#[test]
fn a_newer_rows_diff_is_read_tolerantly() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    plant(&e, &b, &seg1, 2, &[record(2, &tip, true, false)]);
    imported(&mut b);
    let diff = json!({ "changes": [
        { "kind": "hologram", "id": "x1", "change": "added", "op": 0 },
        { "kind": "marker", "id": "m2", "change": "added", "op": 0 } ], "shifts": [] });
    Connection::open(b.db_path())
        .unwrap()
        .execute(
            "UPDATE txs SET diff = ?1 WHERE branch = ?2 AND seq = 2",
            params![diff.to_string(), MAIN],
        )
        .unwrap();
    let txs = b.ops_since(MAIN, 0).unwrap();
    assert_eq!(txs.len(), 2);
    assert_eq!(txs[1].diff.changes.len(), 1);
}

/// Blocker 8: a newer tx this Finisher understood in full is copied (cherry-pick, merge) at
/// this version; a partial one is refused `NEWER_FORMAT {class: "additive"}`.
#[test]
fn understood_newer_txs_are_copied_and_partial_ones_refused() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let made = branch_record(2, &tip, "br1", 1, &tip);
    let understood = record(3, &hash(&made), true, false);
    let partial = record(4, &hash(&understood), true, true);
    plant(&e, &b, &seg1, 2, &[made, understood, partial]);
    imported(&mut b);
    assert_eq!(b.head(MAIN), 4);

    pick(&mut b, "fmain3", "br1").unwrap();
    let mine: Value = serde_json::from_slice(&record_bytes_on(&b, "br1", 2)).unwrap();
    assert_eq!(mine["schemaVersion"], S);
    assert_update_needed(pick(&mut b, "fmain4", "br1").unwrap_err(), 4);

    let e2 = env();
    let (_a, mut c, seg1, tip) = started(&e2);
    let made = branch_record(2, &tip, "br1", 1, &tip);
    let understood = record(3, &hash(&made), true, false);
    let partial = record(4, &hash(&understood), true, true);
    plant(&e2, &c, &seg1, 2, &[made, understood, partial]);
    imported(&mut c);
    assert_update_needed(merge(&mut c, "mg1", None).unwrap_err(), 4);
    merge(&mut c, "mg2", Some(3)).unwrap();
    assert!(markers(&c.snapshot("br1").unwrap().1).contains(&"m3".to_string()));
}

// ---------------------------------------------------------------------------------------------
// Second review of batch 1 (Codex, 2026-11-23).

/// Blocker 1 (and the earlier blocker 2 without the parent's record to find): a fork
/// snapshot marked `partialSince` a version above this one is trusted and marks the branch
/// partial on its own; one marked at a version this Finisher supports (written by older
/// code from a parent it read in part) is not trusted: the fork state is rebuilt from the
/// parent's records, and the branch is writable. Third review, blocker 1: also by a head that
/// stays warm while another connection replaces the row (same fork rev and hash).
#[test]
fn a_fork_snapshot_mark_is_honoured_only_above_this_version() {
    let e = env();
    let (br, at1, at2) = forked_at_2(&e);
    let seed = |version: u32| {
        let mut v = serde_json::to_value(&at1).unwrap();
        v["partialSince"] = json!({ "seq": 2, "schemaVersion": version });
        v
    };

    replace_snapshot(&e, &br, 2, &seed(S + 1));
    let mut a = e.open("a");
    assert_eq!(
        a.snapshot(&br).unwrap().1,
        at1,
        "what this Finisher could build"
    );
    let err = a
        .commit(tx_on(&a, &br, "c1", vec![marker(50)]))
        .unwrap_err();
    assert_update_needed(CoreError::from(err), 2);

    // Third review, blocker 1: the head stays warm while another connection replaces the
    // row by one marked at this version. The fork's rev and hash are unchanged, but the state
    // the head was built from is superseded: it is rebuilt from the parent, not kept.
    set_snapshot(a.db_path(), &br, 2, &seed(S));
    assert_eq!(
        a.snapshot(&br).unwrap(),
        (3, at2.clone()),
        "the warm head is rebuilt from the parent too"
    );
    a.commit(tx_on(&a, &br, "c2", vec![marker(51)])).unwrap();
    let warm = a.snapshot(&br).unwrap();
    a.close().unwrap();
    // Cold, the row marked at this version is passed over the same way.
    let mut a = e.open("a");
    assert_eq!(a.snapshot(&br).unwrap(), warm, "what a cold open builds");
    let ids = markers(&warm.1);
    assert_eq!(ids.len(), 3, "m1, m2 from the parent and c2's: {ids:?}");
    assert!(a.status().warnings.iter().all(|w| w.code != "NEWER_FORMAT"));
    a.commit(tx_on(&a, &br, "c3", vec![marker(52)])).unwrap();
}

/// Blocker 3: a branch whose only state is a newer fork snapshot that does not decode (an
/// unknown enum member under a floor this Finisher meets) opens from its parent's history.
#[test]
fn an_unreadable_fork_snapshot_falls_back_to_the_parent() {
    let e = env();
    let (br, _, at2) = forked_at_2(&e);
    let mut v = serde_json::to_value(&at2).unwrap();
    v["schemaVersion"] = json!(S + 1);
    v["minModelSchemaVersion"] = json!(S);
    v["timelines"][0]["tracks"][0]["kind"] = json!("hologram");
    replace_snapshot(&e, &br, 2, &v);
    let mut a = e.open("a");
    assert_eq!(a.snapshot(&br).unwrap(), (3, at2));
    a.commit(tx_on(&a, &br, "c1", vec![marker(50)])).unwrap();
    assert_eq!(a.head(&br), 4);
}

/// Blocker 4: a fully understood newer tx after a partial one on the same branch is copied
/// (cherry-pick, a merge limited to it): the check is per tx, not the source branch's mark.
#[test]
fn an_understood_newer_tx_after_a_partial_one_is_copied() {
    let setup = |e: &Env| {
        let (_a, mut b, seg1, tip) = started(e);
        let made = branch_record(2, &tip, "br1", 1, &tip);
        let partial = record(3, &hash(&made), true, true);
        let understood = record(4, &hash(&partial), true, false);
        plant(e, &b, &seg1, 2, &[made, partial, understood]);
        imported(&mut b);
        assert_eq!(b.head(MAIN), 4);
        b
    };
    let e = env();
    let mut b = setup(&e);
    pick(&mut b, "fmain4", "br1").unwrap();
    assert!(markers(&b.snapshot("br1").unwrap().1).contains(&"m4".to_string()));
    assert_update_needed(pick(&mut b, "fmain3", "br1").unwrap_err(), 3);

    let e2 = env();
    let mut c = setup(&e2);
    c.merge(MergeReq {
        tx_id: "mg".into(),
        author: "test".into(),
        from: MAIN.into(),
        into: "br1".into(),
        skip_conflicting: false,
        include: Some(vec!["fmain4".into()]),
        source_up_to: None,
        dry_run: false,
        args_hash: None,
        source_generation: None,
    })
    .unwrap();
    let ids = markers(&c.snapshot("br1").unwrap().1);
    assert!(
        ids.contains(&"m4".to_string()) && !ids.contains(&"m3".to_string()),
        "{ids:?}"
    );
}

/// Blocker 6: a newer DB snapshot that does not decode is passed over by replay, so verify
/// lists it apart, not as a snapshot mismatch.
#[test]
fn verify_lists_a_passed_over_snapshot_apart() {
    let e = env();
    let (mut a, b) = pair(&e);
    drop(b);
    for n in 1..=3 {
        a.commit(tx(&a, &format!("t{n}"), vec![marker(n)])).unwrap();
    }
    let at2 = a.project_at(MAIN, 2).unwrap();
    plant_db_snapshot(&a, 2, &at2, |v| {
        v["timelines"][0]["tracks"][0]["kind"] = json!("hologram");
    });
    let report = a.verify();
    let replay = report
        .checks
        .iter()
        .find(|c| c.name == "replay_matches_live")
        .unwrap();
    assert!(replay.ok, "{:?}", replay.details);
    let main = &replay.details["branches"][0];
    assert_eq!(main["snapshotMismatches"], json!([]));
    assert_eq!(main["snapshotsPassedOver"], json!([2]));
}

// ---------------------------------------------------------------------------------------------
// Third review of batch 1 (Codex, 2026-11-23).

/// Blocker 2: copy planning judges each newer tx on the state before it from one forward
/// replay of the source, not a replay of its own from the last snapshot. A partial tx stops
/// periodic snapshots, so `N` understood newer txs after it would otherwise replay
/// `1 + 2 + … + N` rows. Merge and review planning both stay linear in `N`.
#[test]
fn copy_planning_replays_a_newer_range_once() {
    const N: u64 = 60;
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let made = branch_record(2, &tip, "br1", 1, &tip);
    let mut records = vec![made];
    for seq in 3..4 + N {
        let r = record(seq, &hash(records.last().unwrap()), true, seq == 3);
        records.push(r);
    }
    plant(&e, &b, &seg1, 2, &records);
    imported(&mut b);
    assert_eq!(b.head(MAIN), 3 + N);
    let include: Vec<String> = (4..4 + N).map(|s| format!("fmain{s}")).collect();

    let before = fin_store::replays_for_test();
    let plan = b
        .review_plan_including(MAIN, "br1", Some(&include))
        .unwrap();
    let planned = fin_store::replays_for_test() - before;
    assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
    assert!(
        planned <= 2 * N,
        "review planning replayed {planned} rows for {N} txs"
    );

    let before = fin_store::replays_for_test();
    b.merge(MergeReq {
        tx_id: "mg".into(),
        author: "test".into(),
        from: MAIN.into(),
        into: "br1".into(),
        skip_conflicting: false,
        include: Some(include),
        source_up_to: None,
        dry_run: false,
        args_hash: None,
        source_generation: None,
    })
    .unwrap();
    let merged = fin_store::replays_for_test() - before;
    assert!(
        merged <= 2 * N,
        "the merge replayed {merged} rows for {N} txs"
    );
    let ids = markers(&b.snapshot("br1").unwrap().1);
    assert!(
        ids.contains(&format!("m{}", 3 + N)) && !ids.contains(&"m3".to_string()),
        "{ids:?}"
    );
}

/// Blocker 4: the ops of a newer record keep their stored indices. With an unknown op at
/// index 0 and a marker add at 1, this Finisher's tolerant replay names the marker's change
/// op 1, as the newer writer's diff does: the import stores it so, and verify finds the
/// newer writer's own diff (an entry of the unknown op, the marker's at op 1) matching.
#[test]
fn a_newer_diff_keeps_the_op_indices_of_its_record() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    plant(&e, &b, &seg1, 2, &[record_unknown_first(2, &tip)]);
    imported(&mut b);
    let mine = diff_json(&b, MAIN, 2);
    let changes = mine["changes"].as_array().unwrap();
    assert!(!changes.is_empty(), "{mine}");
    assert!(changes.iter().all(|c| c["op"] == 1), "{mine}");

    let mut theirs = mine.clone();
    theirs["changes"].as_array_mut().unwrap().insert(
        0,
        json!({ "kind": "futureThing", "id": "f1", "change": "added", "op": 0 }),
    );
    Connection::open(b.db_path())
        .unwrap()
        .execute(
            "UPDATE txs SET diff = ?1 WHERE branch = ?2 AND seq = 2",
            params![theirs.to_string(), MAIN],
        )
        .unwrap();
    let report = b.verify();
    let diffs = report
        .checks
        .iter()
        .find(|c| c.name == "diffs_match")
        .unwrap();
    assert!(diffs.ok, "{:?}", diffs.details);
    assert_eq!(diffs.details["mismatchCount"], 0);
}

/// Blocker 3 (plan point 6): `tx.get`, the log and the op pages serve a newer record's stored
/// `intent` and diff as written, so an op and a key this Finisher does not know reach clients;
/// Rust callers still read the decoded tx. A record of this version serves its decoded value.
#[test]
fn read_surfaces_serve_a_newer_records_stored_json() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let newer = record(2, &tip, true, true);
    plant(&e, &b, &seg1, 2, std::slice::from_ref(&newer));
    imported(&mut b);
    let intent = serde_json::from_slice::<Value>(&newer).unwrap()["intent"].clone();
    assert_eq!(intent["ops"].as_array().unwrap().len(), 2);
    let diff = diff_json(&b, MAIN, 2);
    let served = |v: Value| {
        assert_eq!(v["rev"], 2);
        assert_eq!(v["tx"], intent, "the stored intent");
        assert_eq!(v["diff"], diff, "the stored diff");
    };

    let fin_store::TxStatus::Committed(c) = b.tx_status("fmain2").unwrap() else {
        panic!("not committed");
    };
    assert_eq!(c.tx.ops.len(), 1, "decoded: the known op");
    served(serde_json::to_value(&c).unwrap());
    let log = serde_json::to_value(b.log(MAIN, None, 10).unwrap()).unwrap();
    served(log["records"][1].clone());
    let (_, page) = b.ops_page_at(MAIN, 1, 5).unwrap();
    served(serde_json::to_value(&page).unwrap()[0].clone());
    let (_, since) = b.ops_since_at(MAIN, 1).unwrap();
    served(serde_json::to_value(&since).unwrap()[0].clone());

    // A record of this version: its decoded value, as before.
    let fin_store::TxStatus::Committed(c) = b.tx_status("t1").unwrap() else {
        panic!("not committed");
    };
    assert_eq!(serde_json::to_value(&c).unwrap(), log["records"][0]);
    assert_eq!(
        log["records"][0]["tx"],
        serde_json::to_value(&c.tx).unwrap()
    );
}

/// Plan point 6, the follow stream: an import's applied newer record (`ImportReport.applied`,
/// `StoreEvent::Applied`, the engine's `applied` event) serves its stored `intent` and diff as
/// written, as the read surfaces do; Rust callers read the decoded tx through it.
#[test]
fn the_follow_stream_serves_a_newer_records_stored_json() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let newer = record(2, &tip, true, true);
    plant(&e, &b, &seg1, 2, std::slice::from_ref(&newer));
    let r = b.import().unwrap();
    assert!(!r.newer && r.error.is_none(), "{r:?}");
    let intent = serde_json::from_slice::<Value>(&newer).unwrap()["intent"].clone();
    let diff = diff_json(&b, MAIN, 2);
    // The import applies `a`'s record 1 (this version's) and the planted newer record 2.
    let revs: Vec<Value> = (r.applied.iter())
        .map(|a| serde_json::to_value(a).unwrap()["rev"].clone())
        .collect();
    assert_eq!(revs, [json!(1), json!(2)]);
    let (known, newer) = (&r.applied[0], &r.applied[1]);
    assert_eq!(
        serde_json::to_value(known).unwrap()["tx"],
        serde_json::to_value(&known.tx).unwrap(),
        "a record of this version: its decoded value"
    );
    assert_eq!(newer.tx.ops.len(), 1, "decoded: the known op");
    let event =
        fin_store::EngineEvent::from_store(&fin_store::StoreEvent::Applied(newer.clone()), None);
    let event = serde_json::to_value(&event).unwrap();
    assert_eq!(event["type"], "applied");
    for v in [serde_json::to_value(newer).unwrap(), event["tx"].clone()] {
        assert_eq!(v["rev"], 2);
        assert_eq!(v["tx"], intent, "the stored intent");
        assert_eq!(v["diff"], diff, "the stored diff");
    }
}

/// Blocker 4, the decoded side: a decoded tx pairs its diff with the ops it decoded, so the
/// stored indices of a record whose unknown op comes first are renumbered on read. A copy
/// past such a partial tx reads its diff as a path step and is not `INVALID_FORMAT`; the
/// partial tx itself is still refused `NEWER_FORMAT`.
#[test]
fn a_copy_past_a_partial_tx_with_its_unknown_op_first_reads_its_diff() {
    let setup = |e: &Env| {
        let (_a, mut b, seg1, tip) = started(e);
        let made = branch_record(2, &tip, "br1", 1, &tip);
        let partial = record_unknown_first(3, &hash(&made));
        let understood = record(4, &hash(&partial), true, false);
        plant(e, &b, &seg1, 2, &[made, partial, understood]);
        imported(&mut b);
        b
    };
    let e = env();
    let mut b = setup(&e);
    let fin_store::TxStatus::Committed(c) = b.tx_status("fmain3").unwrap() else {
        panic!("not committed");
    };
    assert_eq!(c.tx.ops.len(), 1);
    assert!(c.diff.changes.iter().all(|ch| ch.op == 0), "{:?}", c.diff);
    let log = b.log(MAIN, None, 10).unwrap();
    assert!(log.records[2].diff.changes.iter().all(|ch| ch.op == 0));

    let only = ["fmain4".to_string()];
    let plan = b.review_plan_including(MAIN, "br1", Some(&only)).unwrap();
    assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
    let all = b.review_plan(MAIN, "br1").unwrap_err();
    assert_update_needed(CoreError::from(all), 3);
    pick(&mut b, "fmain4", "br1").unwrap();
    assert_update_needed(pick(&mut b, "fmain3", "br1").unwrap_err(), 3);

    let e2 = env();
    let mut c = setup(&e2);
    assert_update_needed(merge(&mut c, "mg", None).unwrap_err(), 3);
    c.merge(MergeReq {
        tx_id: "mg2".into(),
        author: "test".into(),
        from: MAIN.into(),
        into: "br1".into(),
        skip_conflicting: false,
        include: Some(vec!["fmain4".into()]),
        source_up_to: None,
        dry_run: false,
        args_hash: None,
        source_generation: None,
    })
    .unwrap();
    assert!(markers(&c.snapshot("br1").unwrap().1).contains(&"m4".to_string()));
}
