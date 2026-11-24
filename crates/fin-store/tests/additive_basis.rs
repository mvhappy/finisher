//! Arch D39 (#298, plan arch-schema9 Task 3), fourth review of batch 1: a state this Finisher
//! builds in part depends on the snapshot it started from (its basis). The head, its partial
//! mark, copy judgement, historical reads and patch pages all take the same snapshot a cold
//! read takes, and a cached state is kept exactly while that basis is unchanged.

mod additive_support;

use additive_support::*;
use fin_core::CoreError;
use fin_store::{MAIN, MergeReq, Store};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

fn relabel(marker: &str, label: &str) -> Value {
    json!({ "op": "marker.set", "marker": marker, "path": "label", "value": label })
}

/// Blocker 1: a warm head checks the snapshot it was built from before it replays the rows
/// appended since. Another store replaces the branch's fork snapshot (marked at this version:
/// passed over, the fork state comes from the parent) and edits a marker only that rebuilt
/// state holds; the warm head reads what a cold one does instead of failing the replay.
#[test]
fn a_warm_head_checks_its_basis_before_replaying() {
    let e = env();
    let (br, at1, at2) = forked_at_2(&e);
    let m2 = added(&at1, &at2);
    replace_snapshot(&e, &br, 2, &fork_seed(&at1, S + 1));
    let a = e.open("a");
    assert_eq!(a.snapshot(&br).unwrap().1, at1, "partial, warm");

    set_snapshot(a.db_path(), &br, 2, &fork_seed(&at1, S));
    let mut other = e.open("a");
    other
        .commit(tx_on(
            &other,
            &br,
            "c1",
            vec![serde_json::from_value(relabel(&m2, "x")).unwrap()],
        ))
        .unwrap();
    let cold = other.snapshot(&br).unwrap();
    assert_eq!(cold.0, 3);
    assert_eq!(
        a.snapshot(&br).unwrap(),
        cold,
        "the warm head reads what a cold one does"
    );
}

/// `main` with markers 1 and 2 and branch `br1` forked at 1, whose own rows 2..=31 are newer
/// records (the first holds an op this Finisher does not know): `br1` is partial from 2.
fn long_partial_child(e: &Env) -> Store {
    let (_a, mut b, seg1, tip) = started(e);
    let made = branch_record(2, &tip, "br1", 1, &tip);
    plant(e, &b, &seg1, 2, std::slice::from_ref(&made));
    let mut rows = vec![record_on("br1", 2, &tip, true, true)];
    for seq in 3..=31 {
        let r = record_on("br1", seq, &hash(rows.last().unwrap()), true, false);
        rows.push(r);
    }
    plant_child(e, &b, "br1", &made, 2, &rows);
    imported(&mut b);
    assert_eq!(b.head("br1"), 31);
    b
}

/// Blocker 2: a partial head whose rev, tip and snapshot basis are unchanged is kept across
/// another connection's writes (here to another branch): no row of it is replayed again.
#[test]
fn a_partial_head_is_kept_across_unrelated_writes() {
    let e = env();
    let mut b = long_partial_child(&e);
    let warm = b.snapshot("br1").unwrap();
    let mut other = e.open("b");
    for n in 0..5 {
        other
            .commit(tx(&other, &format!("o{n}"), vec![marker(100 + n)]))
            .unwrap();
        let before = fin_store::replays_for_test();
        assert_eq!(b.snapshot("br1").unwrap(), warm);
        let replayed = fin_store::replays_for_test() - before;
        assert_eq!(
            replayed, 0,
            "write {n}: the partial head replayed {replayed} rows"
        );
    }
    assert_eq!(b.head(MAIN), 7);
    assert_update_needed(
        CoreError::from(
            b.commit(tx_on(&b, "br1", "c1", vec![marker(60)]))
                .unwrap_err(),
        ),
        2,
    );
    b.commit(tx(&b, "c2", vec![marker(61)])).unwrap();
}

/// `b` following `main`: 1 (`a`'s), a `branch` record at 2 making `br1` at 1, a newer record
/// adding `m3` at 3, one of this version adding `m4` at 4, and a readable newer DB snapshot at
/// 4 that lacks `m3`. Returns `b`, the last segment and the hash of record 4.
fn snapshot_lacking_m3(e: &Env) -> (Store, fin_store::segment::Segment, String) {
    let (_a, mut b, seg1, tip) = started(e);
    let made = branch_record(2, &tip, "br1", 1, &tip);
    let add = record(3, &hash(&made), true, false);
    let plain = record(4, &hash(&add), false, false);
    let tip4 = hash(&plain);
    let seg2 = plant(e, &b, &seg1, 2, &[made, add, plain]);
    imported(&mut b);
    let mut at4 = b.snapshot(MAIN).unwrap().1;
    assert!(markers(&at4).contains(&"m3".to_string()));
    at4.timelines[0].markers.retain(|m| m.id != "m3");
    plant_db_snapshot(&b, 4, &at4, |_| {});
    (b, seg2, tip4)
}

/// A newer record at 5 removing `m3`.
fn remove_m3(parent: &str) -> Vec<u8> {
    let back = json!({ "op": "marker.add", "id": "m3", "timeline": "tl1", "at": "3",
                       "label": "m3" });
    newer_with(
        MAIN,
        5,
        parent,
        vec![json!({ "op": "marker.remove", "marker": "m3" })],
        vec![back],
    )
}

/// Blocker A (parallel review): the partial mark comes from the same snapshot basis as the
/// head. A cold head that starts from the readable snapshot at 4 skips the removal at 5, so
/// it is partial from 5, after the import that marked it and after a reopen alike.
#[test]
fn a_cold_head_takes_its_mark_from_its_own_basis() {
    let e = env();
    let (b, seg2, tip4) = snapshot_lacking_m3(&e);
    b.close().unwrap();
    let mut b = e.open("b");
    plant(&e, &b, &seg2, 5, &[remove_m3(&tip4)]);
    imported(&mut b);
    assert_eq!(b.head(MAIN), 5);
    let err = b.commit(tx(&b, "c1", vec![marker(70)])).unwrap_err();
    assert_update_needed(CoreError::from(err), 5);
    b.close().unwrap();
    let mut b = e.open("b");
    assert!(!markers(&b.snapshot(MAIN).unwrap().1).contains(&"m3".to_string()));
    let err = b.commit(tx(&b, "c2", vec![marker(71)])).unwrap_err();
    assert_update_needed(CoreError::from(err), 5);
}

/// Blocker 3: copy judgement of a newer tx does not depend on which candidates were judged
/// before it. The removal at 5, judged on the state before it, starts from the readable
/// snapshot at 4 (which lacks `m3`) and is partial; judged after the add at 3, the forward
/// replay restarts at that snapshot too, so it is refused the same way.
#[test]
fn copy_judgement_restarts_at_a_snapshot_it_passes() {
    let e = env();
    let (mut b, seg2, tip4) = snapshot_lacking_m3(&e);
    plant(&e, &b, &seg2, 5, &[remove_m3(&tip4)]);
    imported(&mut b);
    assert_update_needed(pick(&mut b, "fmain5", "br1").unwrap_err(), 5);
    let both = ["fmain3".to_string(), "fmain5".to_string()];
    let err = b
        .review_plan_including(MAIN, "br1", Some(&both))
        .unwrap_err();
    assert_update_needed(CoreError::from(err), 5);
    let err = b
        .merge(MergeReq {
            tx_id: "mg".into(),
            author: "test".into(),
            from: MAIN.into(),
            into: "br1".into(),
            skip_conflicting: false,
            include: Some(both.to_vec()),
            source_up_to: None,
            dry_run: false,
            args_hash: None,
            source_generation: None,
        })
        .unwrap_err();
    assert_update_needed(CoreError::from(err), 5);
}

/// Blocker C (parallel review): a historical read does not rewind a head built from a newer
/// snapshot that it read in part: the state at 2 is the forward replay's, warm and cold.
#[test]
fn a_historical_read_replays_forward_past_a_partial_basis() {
    let e = env();
    let (mut a, b) = pair(&e);
    drop(b);
    for n in 1..=3 {
        a.commit(tx(&a, &format!("t{n}"), vec![marker(n)])).unwrap();
    }
    let at2 = a.project_at(MAIN, 2).unwrap();
    let mut at3 = a.snapshot(MAIN).unwrap().1;
    let first = markers(&at3)[0].clone();
    at3.timelines[0].markers.retain(|m| m.id != first);
    plant_db_snapshot(&a, 3, &at3, |v| v["novel"] = json!({ "x": 1 }));
    assert_eq!(
        a.snapshot(MAIN).unwrap().1,
        at3,
        "the head starts from the snapshot"
    );
    assert_eq!(a.project_at(MAIN, 2).unwrap(), at2, "warm");
    a.close().unwrap();
    let a = e.open("a");
    assert_eq!(a.project_at(MAIN, 2).unwrap(), at2, "cold");
}

/// Blocker 4: a kept patch page end is keyed on the snapshot basis it was built from. After
/// the branch's fork snapshot is replaced (the fork state now comes from the parent and holds
/// `m2`), a page continuing the kept end applies the newer `marker.set` on `m2` as a fresh
/// page at the same cursor does.
#[test]
fn a_kept_page_end_is_dropped_when_its_basis_changes() {
    let e = env();
    let (br, at1, at2) = forked_at_2(&e);
    let m2 = added(&at1, &at2);
    let mut a = e.open("a");
    a.commit(tx_on(&a, &br, "c3", vec![marker(30)])).unwrap();
    let parent = tx_hash(a.db_path(), &br, 3);
    let back = relabel(&m2, &format!("m{}", 2));
    let set = newer_with(&br, 4, &parent, vec![relabel(&m2, "renamed")], vec![back]);
    a.close().unwrap();
    replace_snapshot(&e, &br, 2, &fork_seed(&at1, S + 1));
    let a = e.open("a");
    insert_row(a.db_path(), &br, &set);
    assert_eq!(a.head(&br), 4);
    let (_, first) = a.patches_page_at(&br, 2, 1, u64::MAX).unwrap();
    assert_eq!(first.len(), 1);

    set_snapshot(a.db_path(), &br, 2, &fork_seed(&at1, S));
    let (_, continued) = a.patches_page_at(&br, 3, 1, u64::MAX).unwrap();
    let fresh = e.open("a");
    let (_, expected) = fresh.patches_page_at(&br, 3, 1, u64::MAX).unwrap();
    assert_eq!(
        serde_json::to_value(&continued).unwrap(),
        serde_json::to_value(&expected).unwrap()
    );
    assert!(
        serde_json::to_string(&expected)
            .unwrap()
            .contains("renamed"),
        "{expected:?}"
    );
}

/// Blocker 5: verify leaves out a stored diff's entries for an op that decoded but did not
/// apply here: the newer writer removed an item this Finisher never had.
#[test]
fn verify_leaves_out_the_entries_of_an_op_that_did_not_apply() {
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let delete = json!({ "op": "item.delete", "item": "i999", "mode": "lift" });
    plant(
        &e,
        &b,
        &seg1,
        2,
        &[newer_with(MAIN, 2, &tip, vec![delete], vec![])],
    );
    imported(&mut b);
    let theirs = json!({ "changes": [
        { "kind": "item", "id": "i999", "change": "removed", "op": 0 } ], "shifts": [] });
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

/// Blocker B (parallel review): merge and review planning read each newer `track.move`'s
/// source frame from the same forward replay that judges it, so `N` consecutive understood
/// newer moves after a partial tx stay linear in `N`.
#[test]
fn copy_planning_reads_newer_frames_in_one_replay() {
    const N: u64 = 40;
    let e = env();
    let (_a, mut b, seg1, tip) = started(&e);
    let made = branch_record(2, &tip, "br1", 1, &tip);
    let mut records = vec![made];
    let partial = record(3, &hash(records.last().unwrap()), true, true);
    records.push(partial);
    for seq in 4..4 + N {
        // t1 to index 1, then back to 0, and so on: each moves it.
        let to = (seq + 1) % 2;
        let mv = json!({ "op": "track.move", "track": "t1", "index": to });
        let back = json!({ "op": "track.move", "track": "t1", "index": 1 - to });
        let r = newer_with(
            MAIN,
            seq,
            &hash(records.last().unwrap()),
            vec![mv],
            vec![back],
        );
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
        "review planning replayed {planned} rows for {N} moves"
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
        "the merge replayed {merged} rows for {N} moves"
    );
}

/// Addendum P1: an import keeps the head it builds warm (its watermark is the one read in the
/// import's transaction, as an own append keeps its own), so the reads after it build no
/// head cold.
#[test]
fn an_imported_head_stays_warm() {
    let e = env();
    let (mut a, mut b) = pair(&e);
    b.snapshot(MAIN).unwrap();
    for round in 0..3u64 {
        for n in 0..3 {
            let id = format!("t{round}{n}");
            a.commit(tx(&a, &id, vec![marker(10 * round + n)])).unwrap();
        }
        export(&mut a);
        imported(&mut b);
        let before = fin_store::cold_heads_for_test();
        let _ = b.status();
        assert_eq!(b.head(MAIN), 3 * (round + 1));
        assert_eq!(b.snapshot(MAIN).unwrap(), a.snapshot(MAIN).unwrap());
        let built = fin_store::cold_heads_for_test() - before;
        assert_eq!(
            built, 0,
            "round {round}: {built} heads built cold after the import"
        );
    }
}

/// Sets `bytes` aside in `s`'s quarantine, as a diverged tail's record.
fn quarantined(s: &Store, bytes: &[u8]) {
    Connection::open(s.db_path())
        .unwrap()
        .execute(
            "INSERT INTO quarantine (tx_hash, branch, origin, reason, detail, record_bytes,
                                     added_at, seen_at, current)
             VALUES (?1, 'main', 'local', 'DIVERGED_TAIL', 'planted', ?2, 0, 0, 1)",
            params![hash(bytes), bytes],
        )
        .unwrap();
}

/// Addendum S4: a quarantined newer record is recovered as a copy is
/// (`history::copied_intent`): at this version when this Finisher read all of it, refused
/// `NEWER_FORMAT {class: "additive"}` when it read it only in part (never a misleading
/// `SCHEMA_VERSION`).
#[test]
fn a_quarantined_newer_record_is_recovered_as_a_copy_is() {
    let recover = |unknown: bool| {
        let e = env();
        let (mut a, b) = pair(&e);
        drop(b);
        a.commit(tx(&a, "t1", vec![marker(1)])).unwrap();
        let t1 = tx_hash(a.db_path(), MAIN, 1);
        quarantined(&a, &record(2, &t1, true, unknown));
        let groups = a.recover_groups().unwrap();
        assert_eq!(groups.len(), 1);
        (e, a, groups.into_iter().next().unwrap())
    };
    let (_e, mut a, g) = recover(false);
    assert!(g.recoverable, "{:?}", g.problems);
    let r = a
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
    let copy = r.committed.iter().find(|c| !c.tx.ops.is_empty()).unwrap();
    assert_eq!(copy.tx.schema_version, S);

    let (_e, _a, g) = recover(true);
    assert!(!g.recoverable);
    let p = &g.problems[0];
    assert_eq!(p.reason, "NEWER_FORMAT", "{p:?}");
    let details = p.details.as_deref().unwrap();
    assert_eq!(details["class"], "additive");
    assert_eq!(details["schemaVersion"], S + 1);
}

/// `b` following `main`: 1 (`a`'s), a `branch` record at 2 making `br1` at 1, a newer record
/// adding track `t9` at the bottom at 3, one of this version adding `m4` at 4, a readable
/// newer DB snapshot at 4 that lacks `t9`, and an understood newer `track.move` of `t1` to
/// index 1 at 5 (it applies with `t9` and without).
fn snapshot_lacking_t9(e: &Env) -> Store {
    let (_a, mut b, seg1, tip) = started(e);
    let made = branch_record(2, &tip, "br1", 1, &tip);
    let mut add: Value = serde_json::from_slice(&newer_with(
        MAIN,
        3,
        &hash(&made),
        vec![
            json!({ "op": "track.add", "id": "$t", "timeline": "tl1", "kind": "video",
                     "index": 0 }),
        ],
        vec![json!({ "op": "track.remove", "track": "t9" })],
    ))
    .unwrap();
    add["resolved"][0]["id"] = json!("t9");
    add["bindings"] = json!({ "$t": "t9" });
    let add = serde_json::to_vec(&add).unwrap();
    let plain = record(4, &hash(&add), false, false);
    let mv = newer_with(
        MAIN,
        5,
        &hash(&plain),
        vec![json!({ "op": "track.move", "track": "t1", "index": 1 })],
        vec![json!({ "op": "track.move", "track": "t1", "index": 0 })],
    );
    plant(e, &b, &seg1, 2, &[made, add, plain, mv]);
    imported(&mut b);
    let mut at4 = b.project_at(MAIN, 4).unwrap();
    assert_eq!(tracks(&at4), ["t9", "t1", "t2"]);
    at4.timelines[0].tracks.retain(|t| t.id != "t9");
    plant_db_snapshot(&b, 4, &at4, |_| {});
    b
}

fn tracks(p: &fin_core::Project) -> Vec<String> {
    p.timelines[0].tracks.iter().map(|t| t.id.clone()).collect()
}

/// Blocker N2: a merge reads each candidate's source frame as `state_at` builds it, restarting
/// at a readable snapshot it passes, so the frame does not depend on which candidates are
/// included. The move at 5 reads its frame from the snapshot at 4 (no `t9`: `t1` goes above
/// `t2`) whether or not the add at 3 is merged with it.
#[test]
fn merge_frames_restart_at_a_snapshot_they_pass() {
    let merged = |include: &[&str]| {
        let e = env();
        let mut b = snapshot_lacking_t9(&e);
        let include = include.iter().map(|s| s.to_string()).collect();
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
        tracks(&b.snapshot("br1").unwrap().1)
    };
    assert_eq!(merged(&["fmain5"]), ["t2", "t1"]);
    assert_eq!(merged(&["fmain3", "fmain4", "fmain5"]), ["t9", "t2", "t1"]);
}

/// Fifth review of batch 1 (O1): on a project with nothing above this model version, a warm
/// head checks its basis after another connection's write through the index: no snapshot
/// row's JSON is read (or hashed).
#[test]
fn an_ordinary_warm_head_reads_no_snapshot_json_after_a_foreign_write() {
    let e = env();
    let (mut a, b) = pair(&e);
    drop(b);
    for n in 1..=3 {
        a.commit(tx(&a, &format!("t{n}"), vec![marker(n)])).unwrap();
    }
    let mut other = e.open("a");
    for n in 4..=6 {
        other
            .commit(tx(&other, &format!("t{n}"), vec![marker(n)]))
            .unwrap();
        let before = fin_store::snapshot_reads_for_test();
        assert_eq!(a.head(MAIN), n);
        assert_eq!(a.snapshot(MAIN).unwrap(), other.snapshot(MAIN).unwrap());
        assert_eq!(
            fin_store::snapshot_reads_for_test(),
            before,
            "after write {n}"
        );
    }
}
