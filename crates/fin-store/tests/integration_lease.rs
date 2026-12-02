//! Store integration, lease side (plan Task 11): takeover, the ordering rule after an
//! acquisition, a folder that vanishes and returns, confirmed takeover on sync folders.

use crate::integration_support;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fin_store::lease::{LeaseState, record};
use fin_store::{MAIN, ReadOnlyReason};
use integration_support::*;

/// `main`'s lease record (U2 stage 3 Task 5a: the store holds `main`'s branch lease).
fn main_record(dir: &Path) -> PathBuf {
    dir.join(".finisher").join("leases").join("main.json")
}

fn released(path: &Path) -> bool {
    record::decode_branch(&fs::read(path).unwrap())
        .expect("a v4 record")
        .released
}

#[test]
fn takeover_after_writer_stops() {
    let e = env();
    let mut a = e.create("a");
    let a1 = commit(&mut a, "t1", vec![asset("/m/a.mov")]).bindings["$a"].clone();
    e.flush(&mut a);
    let mut b = e.open("b");
    // B's first attempt (a write's) starts its observations of A's beat.
    b.acquire_for_test(MAIN);
    // The writer stops without a clean close (a crash) with a row not yet exported: its lease
    // is left unreleased by design (Task 5a). With nothing unexported, a dropped lease is
    // released by its table's beat thread, which races the table's stop in the same drop: a
    // loaded host let the release land and B took the lease at once (#1043).
    commit(&mut a, "t2", vec![insert(0, &a1)]);
    drop(a);
    e.advance(44);
    poll_try(&e, &mut b);
    assert_eq!(
        b.read_only_for(MAIN),
        Some(ReadOnlyReason::LeaseHeld),
        "44 s: alive"
    );
    e.advance(2);
    poll_try(&e, &mut b);
    assert_eq!(
        held_epoch(&b),
        None,
        "stale once; the confirming probe comes 5 s later"
    );
    e.advance(5);
    poll_try(&e, &mut b);
    assert_eq!(held_epoch(&b), Some(2), "taken over");
    // A wrote before: B waits out the directory-cache window and imports again first.
    assert_eq!(b.read_only_for(MAIN), Some(ReadOnlyReason::CatchingUp));
    assert_eq!(refused(&mut b, "b1"), "CATCHING_UP");
    e.advance(10);
    poll_try(&e, &mut b);
    assert_eq!(b.read_only_for(MAIN), None);
    let c = commit(&mut b, "b1", vec![insert(0, &a1)]);
    assert_eq!(c.rev, 2);
    e.flush(&mut b);
    assert_eq!(segments(&e.dir).last().unwrap().1.epoch(), 2);
    let f = e.open("f");
    assert_eq!(f.snapshot(MAIN).unwrap(), b.snapshot(MAIN).unwrap());
}

#[test]
fn a_clean_close_releases_the_lease_to_another_server_at_once() {
    let e = env();
    let mut a = e.create("a");
    let a1 = commit(&mut a, "t1", vec![asset("/m/a.mov")]).bindings["$a"].clone();
    e.flush(&mut a);
    let mut b = e.open("b");
    b.acquire_for_test(MAIN);
    assert_eq!(b.read_only_for(MAIN), Some(ReadOnlyReason::LeaseHeld));
    // A follower's close writes nothing.
    let lease = main_record(&e.dir);
    let before = fs::read(&lease).unwrap();
    e.open("c").close().unwrap();
    assert_eq!(
        fs::read(&lease).unwrap(),
        before,
        "a non-holder releases nothing"
    );
    // The holder's close releases: B takes the lease on its next poll, no staleness wait.
    commit(&mut a, "t2", vec![insert(0, &a1)]);
    a.close().unwrap();
    assert!(released(&lease));
    poll_try(&e, &mut b);
    assert_eq!(held_epoch(&b), Some(2), "taken at once");
    // A wrote before: the ordering rule still waits out the directory-cache window.
    assert_eq!(b.read_only_for(MAIN), Some(ReadOnlyReason::CatchingUp));
    e.advance(10);
    poll_try(&e, &mut b);
    assert_eq!(b.read_only_for(MAIN), None);
    assert_eq!(
        folder_tx_ids(&e.dir),
        ["t1", "t2"],
        "the close flushed t2 first"
    );
    let c = commit(&mut b, "b1", vec![insert(1, &a1)]);
    assert_eq!(c.rev, 3);
}

#[test]
fn a_close_with_records_left_unexported_releases_nothing() {
    let e = env();
    let mut a = e.create("a");
    let a1 = commit(&mut a, "t1", vec![asset("/m/a.mov")]).bindings["$a"].clone();
    e.flush(&mut a);
    let mut b = e.open("b");
    commit(&mut a, "t2", vec![insert(0, &a1)]);
    a.fail_next_export_at(fin_store::FailPoint::AfterTempWrite);
    assert!(a.close().is_err());
    poll_try(&e, &mut b);
    assert_eq!(
        b.read_only_for(MAIN),
        Some(ReadOnlyReason::LeaseHeld),
        "still held"
    );
}

/// A poll, then an attempt at `main`'s lease as a write would make (U2 stage 3 Task 6: leases
/// are acquired on demand, never by a poll): what a poll did before.
fn poll_try(e: &Env, s: &mut fin_store::Store) {
    e.poll(s);
    s.acquire_for_test(MAIN);
}

/// Lets `s`'s lease look stopped to others: every heartbeat fails from now on, so it
/// self-fences 20 s later and its record stops changing.
fn freeze(s: &fin_store::Store) {
    s.lease().expect("holding").fail_heartbeats(u32::MAX);
}

/// Polls `s` every 2 s (fake) until it holds the lease; returns the seconds it took.
fn poll_until_held(e: &Env, s: &mut fin_store::Store, max: u64) -> u64 {
    let mut waited = 0;
    while held_epoch(s).is_none() {
        assert!(
            waited <= max,
            "not acquired within {max} s: {:?}",
            s.lease_state()
        );
        e.advance(2);
        waited += 2;
        e.poll(s);
        // Leases are acquired on demand (U2 stage 3 Task 6): try as a write would.
        s.acquire_for_test(fin_store::MAIN);
    }
    waited
}

#[test]
fn ordering_rule_imports_before_writing_after_an_acquisition() {
    // A holds (epoch 1) and commits t1, then stalls before exporting it. B takes over
    // (epoch 2) and exports u1 and u2. A's directory listing does not show u1 yet (a
    // directory cache). A re-acquires (epoch 3). Without the ordering rule, a commit t2 on
    // top of t1 at epoch 3 would export t1+t2 labelled 3 and beat B's line, which others
    // already applied. With it, A waits out the cache window, then waits for the gap, then
    // imports: t1 is set aside and t2 goes on top of u2.
    let e = env();
    let mut a = e.create("a");
    let a1 = commit(&mut a, "t0", vec![asset("/m/a.mov")]).bindings["$a"].clone();
    e.flush(&mut a);
    let mut b = e.open("b");
    commit(&mut a, "t1", vec![insert(0, &a1)]);
    freeze(&a);

    let waited = poll_until_held(&e, &mut b, 80);
    assert!(waited >= 46, "never early: {waited} s");
    e.advance(10);
    poll_try(&e, &mut b);
    commit(&mut b, "u1", vec![insert(5, &a1)]);
    e.flush(&mut b);
    commit(&mut b, "u2", vec![insert(6, &a1)]);
    e.flush(&mut b);
    let segs = segments(&e.dir);
    assert_eq!(segs.len(), 3);
    let u1 = segs[1].0.clone();
    fin_store::scan::hide_for_test(&u1);
    drop(b);

    // A: lost (self-fenced), follows, then re-acquires once B looks stopped.
    e.advance(2);
    poll_try(&e, &mut a);
    assert_eq!(a.read_only_for(MAIN), Some(ReadOnlyReason::LeaseHeld));
    poll_until_held(&e, &mut a, 80);
    assert_eq!(held_epoch(&a), Some(3));
    assert_eq!(refused(&mut a, "t2"), "CATCHING_UP");
    // The window passes; u1 is still not listed, so u2 waits for its predecessor.
    e.advance(10);
    poll_try(&e, &mut a);
    let st = a.status();
    assert_eq!(st.waiting.len(), 1, "{st:?}");
    assert_eq!(refused(&mut a, "t2"), "CATCHING_UP");
    assert_eq!(
        folder_tx_ids(&e.dir),
        ["t0", "u1", "u2"],
        "t1 was never exported"
    );

    // The listing catches up: u1, u2 are imported, t1 is set aside, A writes on top of u2.
    fin_store::scan::unhide_for_test(&u1);
    e.advance(2);
    poll_try(&e, &mut a);
    assert_eq!(a.read_only_for(MAIN), None);
    let t2 = commit(&mut a, "t2", vec![insert(7, &a1)]);
    assert_eq!(t2.rev, 4);
    e.flush(&mut a);
    assert_eq!(folder_tx_ids(&e.dir), ["t0", "u1", "u2", "t2"]);
    let st = a.status();
    assert_eq!(st.quarantine.reasons.get("DIVERGED_TAIL"), Some(&1));
    let w = st.warnings.iter().find(|w| w.code == "QUARANTINE").unwrap();
    assert!(
        w.message
            .contains("DIVERGED_TAIL records are this server's own edits")
    );

    // A fresh follower sees one line and sets nothing aside.
    let mut f = e.open("f");
    poll_try(&e, &mut f);
    assert_eq!(f.snapshot(MAIN).unwrap(), a.snapshot(MAIN).unwrap());
    let fs_ = f.status();
    // `main`'s lease is held by A: `main`'s reason, not the project's (Task 12).
    assert_eq!(
        (
            fs_.quarantine.count,
            fs_.read_only.map(|r| r.reason),
            fs_.branches[0].read_only.as_ref().map(|r| r.reason)
        ),
        (0, None, Some(ReadOnlyReason::LeaseHeld))
    );
}

#[test]
fn reacquiring_our_own_lease_needs_no_wait() {
    // Only another server's writes can be hidden by our directory cache.
    let e = env();
    let mut a = e.create("a");
    let a1 = commit(&mut a, "t1", vec![asset("/m/a.mov")]).bindings["$a"].clone();
    drop(a);
    let mut a = e.open("a");
    a.acquire_for_test(MAIN);
    assert_eq!(held_epoch(&a), Some(2));
    assert_eq!(
        a.read_only_for(MAIN),
        None,
        "writable as soon as it is taken"
    );
    commit(&mut a, "t2", vec![insert(0, &a1)]);
    e.flush(&mut a);
}

#[test]
fn folder_vanishes_then_returns() {
    // Review Focus 2: the folder disappears mid-session (unmounted, renamed).
    let e = env();
    let mut a = e.create("a");
    let a1 = commit(&mut a, "t1", vec![asset("/m/a.mov")]).bindings["$a"].clone();
    e.flush(&mut a);
    let away = e.root.join("away");
    move_folder(&e.dir, &away).unwrap();
    e.advance(1);
    poll_try(&e, &mut a);
    assert_eq!(a.read_only_for(MAIN), Some(ReadOnlyReason::LeaseLost));
    assert!(matches!(a.lease_state(), LeaseState::Lost { .. }));
    assert_eq!(refused(&mut a, "t2"), "LEASE_LOST");
    let st = a.status();
    assert!(st.import_error.is_some(), "{st:?}");
    for _ in 0..3 {
        e.advance(2);
        poll_try(&e, &mut a);
    }
    assert!(!e.dir.exists(), "nothing recreates the folder");
    assert_eq!(a.head(MAIN), 1, "the database is untouched");

    move_folder(&away, &e.dir).unwrap();
    e.advance(2);
    poll_try(&e, &mut a);
    assert_eq!(held_epoch(&a), Some(2), "re-acquired at a new epoch");
    assert_eq!(a.read_only_for(MAIN), None);
    commit(&mut a, "t2", vec![insert(0, &a1)]);
    e.flush(&mut a);
    let segs = segments(&e.dir);
    assert_eq!(segs.iter().map(|s| s.1.epoch()).collect::<Vec<_>>(), [1, 2]);
}

#[test]
fn takeover_on_a_sync_folder_needs_confirmation() {
    let e = env();
    drop(e.create("a"));
    edit_project_file(&e.dir, |f| {
        f.insert("storageOverride".into(), "sync:dropbox".into());
    });
    let mut a = e.open("a");
    let a1 = commit(&mut a, "t1", vec![asset("/m/a.mov")]).bindings["$a"].clone();
    e.flush(&mut a);
    let mut b = e.open("b");
    // A crash with a row not yet exported: left unreleased, not released by the beat thread
    // racing this drop (see `takeover_after_writer_stops`).
    commit(&mut a, "t2", vec![insert(0, &a1)]);
    drop(a);
    // Never automatic on a sync folder, however long the holder is gone. It looks stale
    // only after 300 s there (SYNC-8: a 60 s heartbeat, a 240 s self-fence).
    for _ in 0..14 {
        e.advance(25);
        poll_try(&e, &mut b);
    }
    assert!(
        matches!(b.lease_state(), LeaseState::Stale { .. }),
        "{:?}",
        b.lease_state()
    );
    assert_eq!(b.read_only_for(MAIN), Some(ReadOnlyReason::LeaseHeld));
    let err = fin_core::CoreError::from(b.takeover(false).unwrap_err());
    assert_eq!(err.code, "LEASE_TAKEOVER_REFUSED");
    assert_eq!(err.details["reason"], "CONFIRM_REQUIRED");
    let st = b.takeover(true).unwrap();
    assert!(matches!(st.leases[MAIN], LeaseState::Held { .. }), "{st:?}");
    // The ordering rule's block is `main`'s reason, not the project's (Task 12).
    assert_eq!(st.read_only, None);
    assert_eq!(
        st.branches[0].read_only.as_ref().map(|r| r.reason),
        Some(ReadOnlyReason::CatchingUp)
    );
    e.advance(10);
    poll_try(&e, &mut b);
    assert_eq!(b.read_only_for(MAIN), None);
    commit(&mut b, "b1", vec![insert(0, &a1)]);
}

// ---- Review of 546b7f6: a restarted process re-takes its own lease (server-data lock) ----

/// Forgets what this process knows about its leases on the project folder, as a new process
/// would.
fn restart(e: &Env) {
    fin_store::lease::forget_process_for_test(&e.dir.join(".finisher"));
}

#[test]
fn a_restarted_server_retakes_its_own_lease_at_once() {
    let e = env();
    let mut a = e.create("a");
    let a1 = commit(&mut a, "t1", vec![asset("/m/a.mov")]).bindings["$a"].clone();
    a.close().unwrap();
    restart(&e);
    let mut a = e.open("a");
    a.acquire_for_test(MAIN);
    assert_eq!(held_epoch(&a), Some(2), "{:?}", a.lease_state());
    assert_eq!(a.read_only_for(MAIN), None);
    commit(&mut a, "t2", vec![insert(0, &a1)]);
}

#[test]
fn a_second_process_on_the_same_server_data_follows() {
    let e = env();
    let a = e.create("a");
    restart(&e); // "another process" from here on
    let mut a2 = e.open("a");
    a2.acquire_for_test(MAIN);
    assert_eq!(
        a2.read_only_for(MAIN),
        Some(ReadOnlyReason::LeaseHeld),
        "{:?}",
        a2.lease_state()
    );
    assert_eq!(refused(&mut a2, "x"), "LEASE_HELD");
    // The first process stops: its lock goes with it, and the second re-takes at once.
    drop(a);
    poll_try(&e, &mut a2);
    assert_eq!(held_epoch(&a2), Some(2));
    assert_eq!(a2.read_only_for(MAIN), None);
}

#[test]
fn a_server_data_lock_held_by_someone_else_means_follow() {
    let e = env();
    let a = e.create("a");
    let lock_path = a.db_path().with_file_name("beat.lock");
    drop(a);
    restart(&e);
    let other = fs::File::open(&lock_path).unwrap();
    other.try_lock().unwrap();
    let mut a = e.open("a");
    a.acquire_for_test(MAIN);
    assert_eq!(a.read_only_for(MAIN), Some(ReadOnlyReason::LeaseHeld));
    other.unlock().unwrap();
    poll_try(&e, &mut a);
    assert_eq!(held_epoch(&a), Some(2));
}

// ---- Review of 546b7f6: catch-up gate on sync folders and after a missing lease record ----

#[test]
fn on_a_sync_folder_catching_up_waits_for_files_still_arriving() {
    let e = env();
    drop(e.create("a"));
    edit_project_file(&e.dir, |f| {
        f.insert("storageOverride".into(), "sync:dropbox".into());
    });
    let mut a = e.open("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    e.flush(&mut a);
    let mut b = e.open("b");
    drop(a);
    // A segment the sync client is still writing.
    let arriving = seg_dir(&e.dir).join("00000001-000000000002-000000000002-abcdefabcdef.fseg");
    fs::write(&arriving, br#"{"magic":"finisher-segment""#).unwrap();
    b.takeover(true).unwrap();
    e.advance(12);
    poll_try(&e, &mut b);
    assert_eq!(b.read_only_for(MAIN), Some(ReadOnlyReason::CatchingUp));
    let st = b.status();
    assert!(
        st.warnings.iter().any(|w| w.code == "SYNC_ARRIVING"),
        "{st:?}"
    );
    fs::remove_file(&arriving).unwrap();
    e.advance(2);
    poll_try(&e, &mut b);
    assert_eq!(b.read_only_for(MAIN), None);
}

#[test]
fn a_missing_lease_record_still_waits_when_another_server_wrote() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    e.flush(&mut a);
    drop(a);
    let dot = e.dir.join(".finisher");
    fs::remove_dir_all(dot.join("leases")).unwrap();
    for f in fs::read_dir(&dot).unwrap() {
        let p = f.unwrap().path();
        if p.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("lease.")
        {
            fs::remove_file(p).unwrap();
        }
    }
    let mut b = e.open("b");
    b.acquire_for_test(MAIN);
    assert_eq!(
        held_epoch(&b),
        Some(2),
        "free: taken, above the segment epoch"
    );
    assert_eq!(b.read_only_for(MAIN), Some(ReadOnlyReason::CatchingUp));
    e.advance(10);
    poll_try(&e, &mut b);
    assert_eq!(b.read_only_for(MAIN), None);
}

// ---- Re-review: a cloned server data is another server ----

#[test]
fn a_cloned_server_data_is_another_server_and_follows() {
    // `cp -a` of a live holder's server data on the same host (or a cloned VM): the clone
    // must not take the lease as "its own" and ping-pong it with the original.
    let e = env();
    let mut a = e.create("a");
    let a1 = commit(&mut a, "t1", vec![asset("/m/a.mov")]).bindings["$a"].clone();
    copy_dir(&e.data("a"), &e.data("clone"));
    let mut c = e.open("clone");
    c.acquire_for_test(MAIN);
    assert_ne!(
        c.server_id(),
        a.server_id(),
        "the clone gets a server id of its own"
    );
    assert_eq!(
        c.read_only_for(MAIN),
        Some(ReadOnlyReason::LeaseHeld),
        "{:?}",
        c.lease_state()
    );
    assert!(
        c.status()
            .warnings
            .iter()
            .any(|w| w.code == "SERVER_ID_RENEWED"),
        "{:?}",
        c.status().warnings
    );
    for _ in 0..3 {
        e.advance(2);
        poll_try(&e, &mut a);
        poll_try(&e, &mut c);
    }
    assert_eq!((held_epoch(&a), held_epoch(&c)), (Some(1), None));
    commit(&mut a, "t2", vec![insert(0, &a1)]);
    // The original keeps its id across reopens.
    let id = a.server_id().to_string();
    drop(a);
    restart(&e);
    let a = e.open("a");
    assert_eq!(a.server_id(), id);
    assert_eq!(held_epoch(&a), Some(2));
}

/// `main`'s record deleted under a holder (spec §3.5, §3.13 item 18): the holder can no longer
/// prove its lease and reports `LEASE_LOST`; another server sees the missing record beside
/// the holder's claim as held (`LEASE_HELD`). Both wait for the claim to go stale.
#[test]
fn a_deleted_lease_record_is_lost_to_its_holder_and_held_to_others() {
    let e = env();
    let mut a = e.create("a");
    let mut b = e.open("b");
    fs::remove_file(main_record(&e.dir)).unwrap();
    e.advance(6); // the next heartbeat finds it gone
    poll_try(&e, &mut a);
    poll_try(&e, &mut b);
    assert_eq!(held_epoch(&a), None);
    assert_eq!(
        a.read_only_for(MAIN),
        Some(ReadOnlyReason::LeaseLost),
        "{:?}",
        a.lease_state()
    );
    assert!(matches!(a.lease_state(), LeaseState::Lost { .. }));
    assert_eq!(b.read_only_for(MAIN), Some(ReadOnlyReason::LeaseHeld));
    match b.lease_state() {
        LeaseState::HeldElsewhere { holder, epoch, .. } => {
            assert_eq!((holder, epoch), (a.device_hash_for_test(), 1));
        }
        other => panic!("{other:?}"),
    }
}

/// The same after a restart: our own claim is all that is left and the server-data lock is
/// free, so no process of ours holds a lease: lost, not held by ourselves. While another
/// process of this server data still holds the lock, it stays held.
#[test]
fn a_deleted_lease_record_is_lost_to_a_restarted_holder_and_held_while_another_process_runs() {
    let e = env();
    let a = e.create("a");
    fs::remove_file(main_record(&e.dir)).unwrap();
    restart(&e); // "another process" from here on; the first still holds the lock
    let mut a2 = e.open("a");
    a2.acquire_for_test(MAIN);
    assert_eq!(a2.read_only_for(MAIN), Some(ReadOnlyReason::LeaseHeld));
    drop(a);
    poll_try(&e, &mut a2);
    assert_eq!(
        a2.read_only_for(MAIN),
        Some(ReadOnlyReason::LeaseLost),
        "{:?}",
        a2.lease_state()
    );
    match a2.lease_state() {
        LeaseState::Lost { reason, .. } => assert!(reason.contains("earlier run"), "{reason}"),
        other => panic!("{other:?}"),
    }
    let mut b = e.open("b");
    poll_try(&e, &mut b);
    assert_eq!(b.read_only_for(MAIN), Some(ReadOnlyReason::LeaseHeld));
}

#[cfg(unix)]
#[test]
fn a_store_whose_folder_was_moved_away_releases_the_folder_it_acquired() {
    // #629: a project folder renamed away while its store is open (finisherd fails an open
    // whose folder was swapped, `openTrusted`): the clean close releases that folder's lease
    // where it went.
    let e = env();
    let a = e.create("a");
    let away = e.dir.with_file_name("away");
    move_folder(&e.dir, &away).unwrap();
    let report = a.close().unwrap();
    assert_eq!(report.error, None);
    assert!(released(&main_record(&away)));
    assert!(!e.dir.exists());
}

#[test]
fn a_store_whose_folder_moved_away_takes_no_lease_in_another_project_at_its_path() {
    // #401: the folder renamed away, then another project created at its path by this same
    // server. A create writes its project file (its commit point) before it makes `.finisher/`
    // and takes its lease; a poll of the old store in that window (its own lease lost:
    // `leases/main.json` is missing at the path) took the lease there, and the newcomer opened
    // read-only (`LEASE_HELD`).
    let e = env();
    let mut a = e.create("a");
    let away = e.dir.with_file_name("away");
    move_folder(&e.dir, &away).unwrap();
    // The newcomer's create, between its commit point and its lease: made elsewhere, its
    // project file put at the old path beside an empty `.finisher/`.
    let other = e.root.join("other");
    let b = fin_store::Store::create_with(
        &e.data("a"),
        &other,
        "Other",
        fin_core::Rational::from_int(30),
        None,
        e.opts(),
    )
    .unwrap();
    b.close().unwrap();
    fs::create_dir_all(e.dir.join(".finisher")).unwrap();
    fs::copy(
        other.join("finisher.project.json"),
        e.dir.join("finisher.project.json"),
    )
    .unwrap();
    for _ in 0..3 {
        e.advance(2);
        poll_try(&e, &mut a);
    }
    assert_eq!(held_epoch(&a), None);
    assert_eq!(
        lease_files(&e.dir),
        Vec::<String>::new(),
        "no lease taken in the newcomer's folder"
    );
    // The folder it acquired, where it went, is untouched by the polls.
    assert!(main_record(&away).exists());
}

#[test]
fn a_store_whose_folder_moved_away_exports_nothing_into_another_project_at_its_path() {
    // #401: another project created at the old path by this same server starts at our epoch
    // (1); on the project lease its `lease.json` named our server id and epoch and passed the
    // fence (a branch record names the project's device hash; the fence also checks the
    // folder, `Mend::here`). An export
    // wrote our records into its folder, and the project then failed to open where it went
    // (`PROJECT_ORIGINAL_UNREACHABLE`: the database knew a segment that folder lacks).
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    let away = e.dir.with_file_name("away");
    move_folder(&e.dir, &away).unwrap();
    let b = fin_store::Store::create_with(
        &e.data("a"),
        &e.dir,
        "Other",
        fin_core::Rational::from_int(30),
        None,
        e.opts(),
    )
    .unwrap();
    assert_eq!(held_epoch(&b), Some(1), "the newcomer is at our epoch");
    assert_eq!(e.flush(&mut a), 0, "nothing exported");
    assert!(
        segments(&e.dir).is_empty(),
        "the newcomer's folder untouched"
    );
    assert_eq!(held_epoch(&a), None, "the lease let go");
    assert_eq!(held_epoch(&b), Some(1));
    // Closed and opened where it went: it exports there.
    drop(b.close().unwrap());
    drop(a.close().unwrap());
    let mut moved = e.try_open_at("a", &away).unwrap();
    assert_eq!(moved.read_only_for(MAIN), None);
    // Its first poll takes the lease for the rows left to export (U2 stage 3 Task 6).
    e.poll(&mut moved);
    assert_eq!(e.flush(&mut moved), 1);
    assert_eq!(segments(&away).len(), 1);
}

/// A project folder renamed away from `e.dir` while `a` holds it, and another project of the
/// same server created at the path: at our epoch (1) (#401).
fn newcomer_at_the_old_path(e: &Env) -> fin_store::Store {
    move_folder(&e.dir, e.dir.with_file_name("away")).unwrap();
    let b = fin_store::Store::create_with(
        &e.data("a"),
        &e.dir,
        "Other",
        fin_core::Rational::from_int(30),
        None,
        e.opts(),
    )
    .unwrap();
    assert_eq!(held_epoch(&b), Some(1));
    b
}

#[test]
fn a_moved_stores_heartbeat_never_writes_another_projects_record_at_its_path() {
    let e = env();
    let a = e.create("a");
    let b = newcomer_at_the_old_path(&e);
    // The newcomer's own beats write nothing, so only `a` could change its record.
    b.lease().unwrap().fail_heartbeats(u32::MAX);
    let record = main_record(&e.dir);
    let before = fs::read(&record).unwrap();
    let l = a.lease().unwrap();
    let seen = l.heartbeats();
    e.advance(6);
    let deadline = Instant::now() + Duration::from_secs(5);
    while l.heartbeats() == seen
        && matches!(l.state(), LeaseState::Held { .. })
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(
        matches!(l.state(), LeaseState::Lost { .. }),
        "{:?}",
        l.state()
    );
    assert_eq!(
        fs::read(&record).unwrap(),
        before,
        "the newcomer's record untouched"
    );
}

#[test]
fn a_moved_store_never_rewrites_another_projects_project_file_at_its_path() {
    let e = env();
    let mut a = e.create("a");
    let _b = newcomer_at_the_old_path(&e);
    let file = e.dir.join("finisher.project.json");
    let before = fs::read(&file).unwrap();
    assert!(a.set_collect(fin_store::CollectPolicy::Never).is_err());
    assert_eq!(fs::read(&file).unwrap(), before);
}

/// The lease files in `dir`'s `.finisher/`: every file in `leases/` (records, claims, beats),
/// and the project-scope `lease.json` and claims.
fn lease_files(dir: &std::path::Path) -> Vec<String> {
    let dot = dir.join(".finisher");
    let mut found: Vec<String> = fs::read_dir(&dot)
        .unwrap()
        .map(|d| d.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.starts_with("lease.json") || n.starts_with("lease.claim"))
        .collect();
    if let Ok(leases) = fs::read_dir(dot.join("leases")) {
        found.extend(leases.map(|d| format!("leases/{}", d.unwrap().file_name().display())));
    }
    found
}

#[test]
fn a_moved_store_takes_no_lease_in_a_folder_at_its_path_with_no_project_file() {
    // #401: a copy of another project being made at the path (a file manager makes
    // `.finisher/` before `finisher.project.json`). Our own folder always has its file.
    let e = env();
    let mut a = e.create("a");
    move_folder(&e.dir, e.dir.with_file_name("away")).unwrap();
    fs::create_dir_all(e.dir.join(".finisher")).unwrap();
    for _ in 0..3 {
        e.advance(2);
        poll_try(&e, &mut a);
    }
    assert_eq!(held_epoch(&a), None);
    assert_eq!(lease_files(&e.dir), Vec::<String>::new());
}

#[test]
fn a_moved_store_takes_no_lease_over_in_another_project_at_its_path() {
    let e = env();
    let mut a = e.create("a");
    move_folder(&e.dir, e.dir.with_file_name("away")).unwrap();
    let other = e.root.join("other");
    let b = fin_store::Store::create_with(
        &e.data("a"),
        &other,
        "Other",
        fin_core::Rational::from_int(30),
        None,
        e.opts(),
    )
    .unwrap();
    b.close().unwrap();
    fs::create_dir_all(e.dir.join(".finisher")).unwrap();
    fs::copy(
        other.join("finisher.project.json"),
        e.dir.join("finisher.project.json"),
    )
    .unwrap();
    e.advance(2);
    poll_try(&e, &mut a);
    let err = fin_core::CoreError::from(a.takeover(true).unwrap_err());
    assert_eq!(err.code, "LEASE_TAKEOVER_REFUSED", "{err:?}");
    assert_eq!(held_epoch(&a), None);
    assert_eq!(lease_files(&e.dir), Vec::<String>::new());
}
