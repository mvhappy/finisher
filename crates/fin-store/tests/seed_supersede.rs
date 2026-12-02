//! A folder snapshot that differs from the log (#577, spec §3.4, §3.8, §3.9): seeding skips a
//! seq whose snapshots disagree, compaction never builds on a seed not yet compared or found
//! to differ, and the lease holder supersedes a differing snapshot without touching it.

use crate::integration_support;
use crate::seed_support;

use std::fs;

use fin_core::{SCHEMA_VERSION, Tx};
use fin_store::{At, BranchCreate, MAIN, Store};
use integration_support::*;
use seed_support::*;

/// §3.8 Seeding: a seq at which two on-chain snapshots hold different states seeds nothing,
/// and the next lower one is tried; equal states under different headers are one.
#[test]
fn a_seq_whose_snapshots_disagree_seeds_nothing() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 6);
    let id = a.project_id().to_string();
    let (h4, h6) = (
        tx_hash_at(a.db_path(), MAIN, 4),
        tx_hash_at(a.db_path(), MAIN, 6),
    );
    let (at4, at6) = (
        a.project_at(MAIN, 4).unwrap(),
        a.project_at(MAIN, 6).unwrap(),
    );
    a.close().unwrap();
    write_snapshot(&e.dir, &id, (MAIN, 4, &h4), &at4, "x");
    write_snapshot(&e.dir, &id, (MAIN, 6, &h6), &at6, "x");
    write_snapshot(&e.dir, &id, (MAIN, 6, &h6), &at6, "y");
    let b = e.open("b");
    assert_eq!(
        b.last_rebuild().unwrap().seeded_from_snapshot,
        Some(6),
        "equal states under two headers are one"
    );
    drop(b);
    write_snapshot(&e.dir, &id, (MAIN, 6, &h6), &wrong(at6), "z");
    let mut c = e.open("c");
    assert_eq!(c.last_rebuild().unwrap().seeded_from_snapshot, Some(4));
    e.poll_try(&mut c);
    assert!(!seed_differs(&c), "{:?}", c.status().warnings);
    assert_eq!(c.project_at(MAIN, 6).unwrap().name, "Demo");
}

/// Three one-record segments on `main`, exported, by a holder with a short grace period.
fn three_segments(e: &Env) -> Store {
    let mut a = e.create("a");
    a.set_compaction_grace_for_test(GRACE);
    for i in 0..3 {
        commit(
            &mut a,
            &format!("t{i}"),
            vec![asset(&format!("/m/{i}.mov"))],
        );
        assert_eq!(e.flush(&mut a), 1);
    }
    a
}

fn waits_for_seed(r: &fin_store::CompactReport, what: &str) -> bool {
    r.waiting.iter().any(|(w, why)| w == what && why == "seed")
}

/// §3.9: phase 1 waits for a branch whose state rests on a seed not yet compared
/// (`diffsPending`) or found to differ (`seedDiffers`), and writes nothing.
#[test]
fn phase_1_waits_on_a_seed_not_compared_or_differing() {
    let e = env();
    let mut a = three_segments(&e);
    for key in ["diffsPending.main", "seedDiffers.main"] {
        set_meta(&a, key, Some("2"));
        let r = a.compact(true).unwrap();
        assert!(waits_for_seed(&r, MAIN), "{key}: {r:?}");
        assert!(waits_for_seed(&r, "supersede"), "{key}: {r:?}");
        assert!(r.manifests.is_empty(), "{key}: {r:?}");
        assert!(snapshots(&e.dir, MAIN).is_empty(), "{key}");
        set_meta(&a, key, None);
    }
    let r = a.compact(true).unwrap();
    assert_eq!(r.manifests.len(), 1, "{r:?}");
}

/// S1: while a differing seed holds compaction, status says why and names the fix.
#[test]
fn status_says_why_compaction_waits_on_a_seed() {
    let e = env();
    let a = three_segments(&e);
    set_meta(&a, "seedDiffers.main", Some("2"));
    let w = a
        .status()
        .warnings
        .into_iter()
        .find(|w| w.code == "SEED_DIFFERS")
        .expect("warned");
    assert_eq!(w.details.unwrap()["compactionWaits"], true);
    assert!(w.message.contains("compaction"), "{}", w.message);
    assert!(w.fix.unwrap().contains("fin project rebuild"));
}

/// §3.9: phase 2 waits too (status `waiting`, reason `seed`), deleting nothing, and
/// finishes once the seed is settled.
#[test]
fn phase_2_waits_on_a_seed() {
    let e = env();
    let mut a = three_segments(&e);
    assert_eq!(a.compact(true).unwrap().manifests.len(), 1);
    let before = segments(&e.dir).len();
    set_meta(&a, "seedDiffers.main", Some("2"));
    e.advance(GRACE.as_secs() + 1);
    let r = e.poll_try(&mut a).compact;
    assert!(r.finished.is_empty(), "{r:?}");
    let p = &a.compaction_status().pending;
    assert_eq!(p.len(), 1, "{p:?}");
    assert_eq!(
        (p[0].state.as_str(), p[0].reason.as_deref()),
        ("waiting", Some("seed"))
    );
    assert_eq!(segments(&e.dir).len(), before, "nothing deleted");
    set_meta(&a, "seedDiffers.main", None);
    e.advance_held(&a, 61);
    let r = e.poll_try(&mut a).compact;
    assert_eq!(r.finished.len(), 1, "{r:?}");
}

/// Commits `n` records on `branch` (an asset each), each exported in its own segment.
fn on_branch(e: &Env, s: &mut Store, branch: &str, prefix: &str, n: usize) {
    for i in 0..n {
        let id = format!("{prefix}{i}");
        s.commit(Tx {
            tx_id: id.clone(),
            author: "test".into(),
            branch: branch.into(),
            base_rev: s.head(branch),
            schema_version: SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
            ops: vec![asset(&format!("/m/{id}.mov"))],
        })
        .unwrap();
        assert_eq!(e.flush(s), 1, "{id}");
    }
}

fn make_branch(s: &mut Store, name: &str) -> String {
    let head = s.head(MAIN);
    s.create_branch(BranchCreate {
        tx_id: format!("mk-{name}"),
        author: "test".into(),
        name: Some(name.into()),
        from: MAIN.into(),
        at: Some(At::Seq(head)),
        dry_run: false,
        args_hash: None,
    })
    .unwrap()
    .branch
    .id
}

/// §3.9: a child's state rests on its parent's at the fork, so a seed on an ancestor holds
/// the child's compaction too.
#[test]
fn a_child_waits_on_its_parents_seed() {
    let e = env();
    let mut a = three_segments(&e);
    let br = make_branch(&mut a, "side");
    e.flush(&mut a);
    on_branch(&e, &mut a, &br, "b", 3);
    set_meta(&a, "diffsPending.main", Some("2"));
    let r = a.compact(true).unwrap();
    assert!(waits_for_seed(&r, &br), "{r:?}");
    assert!(r.manifests.is_empty(), "{r:?}");
}

/// #577 "a child branch ever seeds", U2 stage 2 (spec 4 §4.9.2): a rebuild never seeds a
/// child from a snapshot (its own first record is its `branch` record, so a seed stops below
/// it), even with one in its own directory at its head; `main` has no `branch` record, so it
/// seeds as far as its snapshots go. The child is rebuilt by replay to the same state.
#[test]
fn a_child_branch_never_seeds_from_a_snapshot() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 2);
    let br = make_branch(&mut a, "side");
    for i in 0..3 {
        a.commit(Tx {
            tx_id: format!("b{i}"),
            author: "test".into(),
            branch: br.clone(),
            base_rev: a.head(&br),
            schema_version: SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
            ops: vec![asset(&format!("/m/b{i}.mov"))],
        })
        .unwrap();
    }
    let id = a.project_id().to_string();
    let head = a.head(&br);
    let hash = tx_hash_at(a.db_path(), &br, head);
    let at = a.project_at(&br, head).unwrap();
    let want = a.project_at(&br, head).unwrap();
    // `main`: 1 and 2; the child: its `branch` record at 3, then 4 to 6.
    assert_eq!((a.head(MAIN), head), (2, 6));
    let h2 = tx_hash_at(a.db_path(), MAIN, 2);
    let at2 = a.project_at(MAIN, 2).unwrap();
    a.close().unwrap();
    write_snapshot(&e.dir, &id, (&br, head, &hash), &at, "x");
    write_snapshot(&e.dir, &id, (MAIN, 2, &h2), &at2, "x");
    let mut b = e.open("b");
    assert_eq!(
        meta(&b, &format!("diffsPending.{br}")),
        None,
        "the child is not seeded"
    );
    assert_eq!(
        meta(&b, "diffsPending.main"),
        Some("2".to_string()),
        "main seeds at its snapshot"
    );
    e.poll_try(&mut b);
    assert_eq!(b.project_at(&br, head).unwrap(), want);
    assert!(!seed_differs(&b), "{:?}", b.status().warnings);
}

/// §3.8 Superseding: the holder whose database was rebuilt from the log writes a snapshot at
/// the exported head, above the differing one, which stays as it is; a fresh database seeds
/// from the new one, once.
#[test]
fn the_holder_supersedes_a_differing_snapshot_above_it() {
    let e = env();
    let (mut s, lie) = rebuilt_after_a_lie(&e, 6, 4);
    let lie_bytes = fs::read(snap_dir(&e.dir, MAIN).join(&lie)).unwrap();
    e.poll_try(&mut s);
    let all = snapshots(&e.dir, MAIN);
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(
        all.iter().any(|n| n.starts_with("000000000006-")),
        "{all:?}"
    );
    assert_eq!(
        fs::read(snap_dir(&e.dir, MAIN).join(&lie)).unwrap(),
        lie_bytes,
        "the differing snapshot is never modified"
    );
    for _ in 0..3 {
        e.poll_try(&mut s);
    }
    assert_eq!(snapshots(&e.dir, MAIN).len(), 2, "written once");
    let mut c = e.open("c");
    assert_eq!(c.last_rebuild().unwrap().seeded_from_snapshot, Some(6));
    e.poll_try(&mut c);
    assert!(!seed_differs(&c), "{:?}", c.status().warnings);
}

/// At the differing snapshot's own seq the two disagree, so that seq seeds nothing; once the
/// exported head moves, the second (and last) file goes there.
#[test]
fn at_the_differing_seq_the_second_file_waits_for_the_head_to_move() {
    let e = env();
    let (mut s, _) = rebuilt_after_a_lie(&e, 6, 6);
    e.poll_try(&mut s);
    let at6: Vec<_> = snapshots(&e.dir, MAIN);
    assert_eq!(at6.len(), 2, "{at6:?}");
    assert!(
        at6.iter().all(|n| n.starts_with("000000000006-")),
        "{at6:?}"
    );
    let c = e.open("c");
    assert_eq!(c.last_rebuild().unwrap().seeded_from_snapshot, None);
    drop(c);
    commit(&mut s, "late", vec![asset("/m/late.mov")]);
    e.flush(&mut s);
    for _ in 0..3 {
        e.poll_try(&mut s);
    }
    let all = snapshots(&e.dir, MAIN);
    assert_eq!(all.len(), 3, "{all:?}");
    assert!(
        all.iter().any(|n| n.starts_with("000000000007-")),
        "{all:?}"
    );
    let mut d = e.open("d");
    assert_eq!(d.last_rebuild().unwrap().seeded_from_snapshot, Some(7));
    e.poll_try(&mut d);
    assert!(!seed_differs(&d), "{:?}", d.status().warnings);
    commit(&mut s, "later", vec![asset("/m/later.mov")]);
    e.flush(&mut s);
    for _ in 0..3 {
        e.poll_try(&mut s);
    }
    assert_eq!(snapshots(&e.dir, MAIN).len(), 3, "at most two files");
}

/// A matching snapshot is left alone: nothing is written.
#[test]
fn a_matching_snapshot_is_not_superseded() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 6);
    let id = a.project_id().to_string();
    let hash = tx_hash_at(a.db_path(), MAIN, 4);
    let at = a.project_at(MAIN, 4).unwrap();
    a.close().unwrap();
    write_snapshot(&e.dir, &id, (MAIN, 4, &hash), &at, "x");
    let mut b = e.open("b");
    poll_until_held(&e, &mut b);
    for _ in 0..3 {
        e.poll_try(&mut b);
    }
    assert!(!seed_differs(&b));
    assert_eq!(snapshots(&e.dir, MAIN).len(), 1);
}

/// A server that does not hold the lease repairs nothing, even with a log-built database.
#[test]
fn a_server_without_the_lease_repairs_nothing() {
    let e = env();
    let (mut s, _) = rebuilt_after_a_lie(&e, 6, 4);
    s.set_test_lease(0, false);
    for _ in 0..3 {
        e.poll_try(&mut s);
    }
    assert_eq!(snapshots(&e.dir, MAIN).len(), 1);
}

/// §3.9 phase 1 step 4: a differing snapshot at the exported head is left in place and a new
/// one written (it never blocks compaction); with a matching one there too, that one is
/// used.
#[test]
fn phase_1_writes_its_own_snapshot_beside_a_differing_one() {
    for with_good in [false, true] {
        let e = env();
        let mut a = three_segments(&e);
        let id = a.project_id().to_string();
        let hash = tx_hash_at(a.db_path(), MAIN, 3);
        let at = a.project_at(MAIN, 3).unwrap();
        // The supersede checks now (nothing there), so it does not run before phase 1 below:
        // phase 1 places its own snapshot beside the differing one.
        assert!(a.compact(false).unwrap().manifests.is_empty());
        let lie = write_snapshot(&e.dir, &id, (MAIN, 3, &hash), &wrong(at.clone()), "x");
        let good = with_good.then(|| write_snapshot(&e.dir, &id, (MAIN, 3, &hash), &at, "y"));
        let r = a.compact(true).unwrap();
        assert_eq!(r.manifests.len(), 1, "{r:?}");
        let m: serde_json::Value = {
            let dir = e.dir.join(".finisher").join("compaction");
            let f = fs::read_dir(dir).unwrap().next().unwrap().unwrap().path();
            serde_json::from_slice(&fs::read(f).unwrap()).unwrap()
        };
        let named = m["snapshot"].as_str().unwrap().to_string();
        assert_ne!(named, lie);
        if let Some(good) = good {
            assert_eq!(named, good);
        }
        assert_eq!(snapshots(&e.dir, MAIN).len(), 2, "{with_good}");
        e.advance(GRACE.as_secs() + 1);
        let r = e.poll_try(&mut a).compact;
        assert_eq!(r.finished.len(), 1, "{with_good}: {r:?}");
    }
}

/// `b`, seeded from a matching snapshot at 4 of 6 commits, whose background replay step
/// fails (the branch's start is gone); the rev-0 snapshot row taken out.
fn failing_replay(e: &Env) -> (Store, String) {
    let mut a = e.create("a");
    commits(&mut a, 6);
    let id = a.project_id().to_string();
    let hash = tx_hash_at(a.db_path(), MAIN, 4);
    let at = a.project_at(MAIN, 4).unwrap();
    a.close().unwrap();
    write_snapshot(&e.dir, &id, (MAIN, 4, &hash), &at, "x");
    let mut b = e.open("b");
    assert_eq!(meta(&b, "diffsPending.main"), Some("4".into()));
    assert!(uncompared(&b).is_none(), "pending alone");
    let c = rusqlite::Connection::open(b.db_path()).unwrap();
    let rev0: String = c
        .query_row(
            "SELECT json FROM snapshots WHERE branch = 'main' AND seq = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    c.execute(
        "DELETE FROM snapshots WHERE branch = 'main' AND seq = 0",
        [],
    )
    .unwrap();
    e.poll_try(&mut b);
    assert_eq!(meta(&b, "diffsPending.main"), Some("4".into()));
    (b, rev0)
}

fn uncompared(s: &Store) -> Option<fin_store::Warning> {
    s.status()
        .warnings
        .into_iter()
        .find(|w| w.code == "SEED_UNCOMPARED")
}

/// A replay step that keeps failing leaves `diffsPending`: status says so (`SEED_UNCOMPARED`,
/// naming the branch whose step failed), that compaction waits, and names `fin project
/// rebuild`; a later step that succeeds clears it.
#[test]
fn a_replay_that_keeps_failing_is_warned() {
    let e = env();
    let (mut b, rev0) = failing_replay(&e);
    let w = uncompared(&b).expect("warned");
    let d = w.details.unwrap();
    assert_eq!(d["compactionWaits"], true);
    assert_eq!(d["seqs"][MAIN], 4);
    assert_eq!(d["branch"], MAIN);
    // Known keys (#762): status warnings are not journaled; this keeps the table honest.
    for k in d.as_object().unwrap().keys() {
        let known = fin_core::events::names::DETAIL_KEYS.get(k).is_some();
        assert!(known, "{k} is not in DETAIL_KEYS");
    }
    assert!(
        d["replayFailed"].as_str().is_some_and(|c| !c.is_empty()),
        "{d}"
    );
    assert!(w.fix.unwrap().contains("fin project rebuild"));
    assert!(w.message.contains("compaction"), "{}", w.message);
    rusqlite::Connection::open(b.db_path())
        .unwrap()
        .execute(
            "INSERT INTO snapshots (branch, seq, json) VALUES ('main', 0, ?1)",
            [rev0],
        )
        .unwrap();
    e.poll_try(&mut b);
    assert!(uncompared(&b).is_none(), "{:?}", uncompared(&b));
    assert_eq!(meta(&b, "diffsPending.main"), None);
}

/// The fix it names works: a manual rebuild of a database whose seed is still uncompared takes
/// no seed (it replays the log), and the warning is gone with the old database.
#[test]
fn a_manual_rebuild_of_an_uncompared_seed_replays_the_log() {
    let e = env();
    let (mut b, _) = failing_replay(&e);
    assert!(uncompared(&b).is_some());
    let r = b.rebuild().unwrap();
    assert_eq!(r.seeded_from_snapshot, None);
    assert!(uncompared(&b).is_none(), "{:?}", uncompared(&b));
    assert_eq!(meta(&b, "diffsPending.main"), None);
    e.poll_try(&mut b);
    assert!(uncompared(&b).is_none());
    assert!(b.verify().ok);
}

/// O4: a forced run checks a branch whose supersede check waits at once.
#[test]
fn a_forced_run_clears_the_supersedes_wait() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 6);
    e.flush(&mut a);
    a.compact(false).unwrap();
    let id = a.project_id().to_string();
    let hash = tx_hash_at(a.db_path(), MAIN, 4);
    let at = wrong(a.project_at(MAIN, 4).unwrap());
    write_snapshot(&e.dir, &id, (MAIN, 4, &hash), &at, "x");
    // A segment still arriving: the fresh read waits.
    let junk = e
        .dir
        .join(".finisher")
        .join("segments")
        .join(MAIN)
        .join("00000009-000000000099-000000000099-0123456789ab.fseg");
    fs::write(&junk, b"{\"magic\":\"finisher-seg").unwrap();
    e.advance_held(&a, 61);
    let r = a.compact(false).unwrap();
    assert!(r.waiting.iter().any(|(w, _)| w == MAIN), "{r:?}");
    fs::remove_file(&junk).unwrap();
    a.compact(false).unwrap();
    assert_eq!(snapshots(&e.dir, MAIN).len(), 1, "waits its retry delay");
    a.compact(true).unwrap();
    assert_eq!(snapshots(&e.dir, MAIN).len(), 2, "forced: checked at once");
}

/// O2: while a branch's seed was settled only by a partial replay (`seedPartial`), the
/// supersede writes nothing (an older holder would otherwise trade snapshots with a newer).
#[test]
fn a_seed_settled_by_a_partial_replay_stops_the_supersede() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 6);
    e.flush(&mut a);
    let id = a.project_id().to_string();
    let hash = tx_hash_at(a.db_path(), MAIN, 4);
    let at = wrong(a.project_at(MAIN, 4).unwrap());
    write_snapshot(&e.dir, &id, (MAIN, 4, &hash), &at, "x");
    set_meta(&a, "seedPartial.main", Some("4"));
    // Listed again: the new name would be checked.
    e.advance_held(&a, 61);
    let r = a.compact(false).unwrap();
    assert!(waits_for_seed(&r, MAIN), "{r:?}");
    assert_eq!(snapshots(&e.dir, MAIN).len(), 1);
    let w = a
        .status()
        .warnings
        .into_iter()
        .find(|w| w.code == "SEED_PARTIAL")
        .expect("status says so");
    assert_eq!(w.details.unwrap()["seqs"][MAIN], 4);
    set_meta(&a, "seedPartial.main", None);
    a.compact(false).unwrap();
    assert_eq!(snapshots(&e.dir, MAIN).len(), 2);
}

/// O2 scope: a partial-replay seed on a child stops only that child's supersede (and its
/// descendants'), not `main`'s.
#[test]
fn a_partial_replay_seed_on_a_child_leaves_main_supersede_alone() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 6);
    let br = make_branch(&mut a, "side");
    e.flush(&mut a);
    let id = a.project_id().to_string();
    let hash = tx_hash_at(a.db_path(), MAIN, 4);
    let at = wrong(a.project_at(MAIN, 4).unwrap());
    write_snapshot(&e.dir, &id, (MAIN, 4, &hash), &at, "x");
    set_meta(&a, &format!("seedPartial.{br}"), Some("7"));
    e.advance_held(&a, 61);
    a.compact(false).unwrap();
    let all = snapshots(&e.dir, MAIN);
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(
        all.iter().any(|n| n.starts_with("000000000006-")),
        "{all:?}"
    );
}

/// A partial-replay seed's record goes with the rows when its branch is rewound below it.
#[test]
fn a_rewind_clears_a_partial_replay_seed() {
    let e = env();
    let s = integration_support::diverge::split(
        &e,
        |_| {},
        |a| {
            commit(a, "late", vec![asset("/m/late.mov")]);
        },
        integration_support::diverge::winner,
    );
    let mut f = s.f;
    assert_eq!(f.head(MAIN), 2, "F applied A's late record");
    set_meta(&f, "seedPartial.main", Some("2"));
    e.poll_try(&mut f);
    assert_eq!(meta(&f, "seedPartial.main"), None);
}
