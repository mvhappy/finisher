//! The ordering rule is per branch (U2 stage 3 Task 7; spec 4 §4.9.3 "The ordering rule is per
//! branch", §3.6):
//!
//! - after acquiring `b`, commits and exports on `b` wait (`CATCHING_UP`, `details.branch`)
//!   until a pass that started at the new epoch has resolved `b`'s chain; the other held
//!   branches keep committing and exporting;
//! - the directory-cache wait applies only when `b`'s replaced record, a claim of `b` or a
//!   segment of `b` belongs to another server;
//! - the sync gate looks at `segments/<b>/` only;
//! - an export round skips a branch its fence pass finds lost and writes the others;
//! - #578's seed `CATCHING_UP` and the lease's on one branch are one refusal with both causes.

use crate::integration_support;
use crate::ordering_support;

use std::fs;
use std::sync::{Arc, Mutex};
use std::thread;

use fin_store::lease::{MonoClock, names};
use fin_store::{MAIN, ReadOnlyReason, Store, StoreAccess, TickOptions, TickPoint};
use integration_support::*;
use ordering_support::*;

#[test]
fn acquiring_a_branch_blocks_only_that_branch() {
    let e = env();
    let ids = released_branches(&e, &["side"]);
    let side = &ids[0];
    written_by(&e, "s", side, "s1");
    let mut a = e.open("a");
    on(&e, &mut a, "m1", MAIN);
    // `side`'s record names S: its block waits out the directory cache.
    let err = try_once(&mut a, "a1", side).unwrap_err();
    assert_eq!(err.details["branch"], side.as_str(), "{err:?}");
    assert!(retry_ms(&err) > 0);
    assert!(held(&a, side).is_some(), "kept for the retry");
    // `main` is not blocked by `side`'s acquisition.
    assert_eq!(a.read_only_for(MAIN), None);
    try_once(&mut a, "m2", MAIN).unwrap();
    assert_eq!(a.read_only_for(side), Some(ReadOnlyReason::CatchingUp));
    let status = a.status();
    let row = |b: &str| {
        status
            .branches
            .iter()
            .find(|r| r.branch == b)
            .unwrap()
            .read_only
            .clone()
    };
    assert_eq!(row(MAIN), None);
    assert_eq!(
        row(side).map(|r| r.reason),
        Some(ReadOnlyReason::CatchingUp)
    );
    e.advance(11);
    e.poll(&mut a);
    try_once(&mut a, "a1", side).unwrap();
}

#[test]
fn the_wait_applies_only_when_another_server_wrote_the_branch() {
    let e = env();
    let ids = released_branches(&e, &["side", "other", "third"]);
    let (side, other, third) = (&ids[0], &ids[1], &ids[2]);
    written_by(&e, "s", side, "s1");
    written_by(&e, "s", other, "o1");
    // `third`'s record is gone (not synced yet); the only writes by another server in the
    // folder are on `side` and `other`.
    for f in fs::read_dir(e.dir.join(".finisher").join(names::LEASES_DIR)).unwrap() {
        let f = f.unwrap().path();
        if f.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(third.as_str())
        {
            fs::remove_file(f).unwrap();
        }
    }
    let mut a = e.open("a");
    // Our own released record: no wait.
    try_once(&mut a, "m1", MAIN).unwrap();
    // A missing record, and nothing of another server in `segments/<third>/`: no wait.
    try_once(&mut a, "t1", third).unwrap();
    // Another server's record: the wait.
    let err = try_once(&mut a, "x1", side).unwrap_err();
    assert_eq!(retry_ms(&err), 10_000, "{err:?}");
}

#[test]
fn the_sync_gate_looks_at_the_branchs_own_directory() {
    let e = env();
    let ids = released_branches(&e, &["side", "other", "third"]);
    let (side, other, third) = (&ids[0], &ids[1], &ids[2]);
    let mut a = e.open("a");
    a.set_test_storage_kind(fin_store::storage_kind::StorageKind::Sync(
        fin_store::conflict_names::Provider::Dropbox,
    ));
    // Something of `other` is still arriving.
    let arriving = branch_dir(&e, other).join("arriving.fseg");
    fs::write(&arriving, b"not yet").unwrap();
    fin_store::scan::mark_placeholder(&arriving);
    try_once(&mut a, "s1", side).unwrap();
    // Something of `third` is: `third` waits for it.
    let mine = branch_dir(&e, third).join("arriving.fseg");
    fs::write(&mine, b"not yet").unwrap();
    fin_store::scan::mark_placeholder(&mine);
    let err = try_once(&mut a, "t1", third).unwrap_err();
    assert_eq!(err.details["branch"], third.as_str(), "{err:?}");
    retry_ms(&err);
    // A poll's full pass sees both arriving: it keeps `third` blocked, not `side`.
    e.advance(11);
    e.poll(&mut a);
    assert_eq!(a.read_only_for(third), Some(ReadOnlyReason::CatchingUp));
    assert_eq!(a.read_only_for(side), None);
    fin_store::scan::clear_placeholders();
}

/// A store behind a mutex, as fin-node keeps it.
#[derive(Clone)]
struct Shared(Arc<Mutex<Store>>);

impl StoreAccess for Shared {
    fn with<R>(&mut self, f: impl FnOnce(&mut Store) -> R) -> Option<R> {
        Some(f(&mut self.0.lock().unwrap()))
    }
}

#[test]
fn an_export_round_skips_a_branch_lost_in_its_pass_and_writes_the_others() {
    let e = env();
    let ids = released_branches(&e, &["side"]);
    let side = &ids[0];
    let mut a = e.open("a");
    on(&e, &mut a, "m1", MAIN);
    on(&e, &mut a, "s1", side);
    e.poll(&mut a);
    e.advance(3);
    let (mains, sides) = (sorted_files(&e, MAIN).len(), sorted_files(&e, side).len());
    // After the poll's import pass checked the leases, right before the export round's fence
    // pass, another server takes `main` over: that pass is the first to see it.
    a.poll_now_for_test();
    let hooks = a.tick_hooks();
    hooks.hang(TickPoint::ExportFence);
    let shared = Shared(Arc::new(Mutex::new(a)));
    let (now, mut access) = (e.clock.now(), shared.clone());
    let tick = thread::spawn(move || Store::tick_phased(&mut access, now, TickOptions::default()));
    hooks.wait_hung();
    fin_store::lease::take_over_branch_record_for_test(&e.dir.join(".finisher"), MAIN);
    hooks.release();
    let r = tick.join().unwrap().unwrap().expect("the tick ran");
    assert_eq!(r.export.segments_written, 1, "{:?}", r.export);
    assert_eq!(
        sorted_files(&e, MAIN).len(),
        mains,
        "written under a lost lease"
    );
    assert_eq!(
        sorted_files(&e, side).len(),
        sides + 1,
        "the held branch waits"
    );
}

#[test]
fn a_blocked_branch_exports_once_caught_up_and_the_others_meanwhile() {
    let e = env();
    let ids = released_branches(&e, &["side"]);
    let side = &ids[0];
    let mut a = e.open("a");
    on(&e, &mut a, "s1", side);
    // `side`'s rows are left unexported, its lease let go; another server takes and releases
    // it, so its record names that server.
    a.release_for_test(side);
    let mut s = e.open("s");
    assert!(s.acquire_for_test(side));
    s.close().unwrap();
    let sides = sorted_files(&e, side).len();
    on(&e, &mut a, "m1", MAIN);
    let mains = sorted_files(&e, MAIN).len();
    // The poll acquires `side` again (rows to export): blocked for the directory cache.
    e.flush(&mut a);
    assert!(held(&a, side).is_some());
    assert_eq!(
        sorted_files(&e, MAIN).len(),
        mains + 1,
        "main waits for side"
    );
    assert_eq!(
        sorted_files(&e, side).len(),
        sides,
        "exported before catching up"
    );
    e.advance(11);
    e.poll(&mut a);
    e.flush(&mut a);
    assert_eq!(sorted_files(&e, side).len(), sides + 1);
}

#[test]
fn a_seed_and_the_lease_on_one_branch_are_one_refusal_with_both_causes() {
    let e = env();
    let ids = released_branches(&e, &["side"]);
    let side = &ids[0];
    let mut s = e.open("s");
    assert!(s.acquire_for_test(side));
    s.close().unwrap();
    let mut a = e.open("a");
    let err = try_once(&mut a, "a1", side).unwrap_err();
    retry_ms(&err);
    seed_differs(&a, side);
    let err = try_once(&mut a, "a1", side).unwrap_err();
    assert!(retry_ms(&err) > 0, "{err:?}");
    assert_eq!(err.details["branch"], side.as_str(), "{err:?}");
    assert_eq!(err.details["seedBranch"], side.as_str(), "{err:?}");
    // The lease's block lifts; the seed's stays, and status reports it.
    e.advance(11);
    e.poll(&mut a);
    assert_eq!(a.read_only_for(side), Some(ReadOnlyReason::CatchingUp));
    let status = a.status();
    let row = status.branches.iter().find(|r| r.branch == *side).unwrap();
    assert_eq!(
        row.read_only.as_ref().map(|r| r.reason),
        Some(ReadOnlyReason::CatchingUp)
    );
    let err = try_once(&mut a, "a1", side).unwrap_err();
    assert_eq!(err.details["seedBranch"], side.as_str(), "{err:?}");
    assert!(err.details.get("retryAfterMs").is_none(), "{err:?}");
}

#[test]
fn a_seed_reason_is_scoped_to_the_branch_whose_seed_differs() {
    let e = env();
    let ids = released_branches(&e, &["side"]);
    let side = &ids[0];
    let a = e.open("a");
    seed_differs(&a, MAIN);
    let status = a.status();
    let row = status.branches.iter().find(|r| r.branch == *side).unwrap();
    let ro = row
        .read_only
        .as_ref()
        .expect("side catches up with main's seed");
    assert_eq!(
        (ro.reason, ro.scope.as_str()),
        (ReadOnlyReason::CatchingUp, MAIN)
    );
    assert_eq!(a.read_only_for(side), Some(ReadOnlyReason::CatchingUp));
}

/// `branch`'s seed is recorded as differing (#578).
fn seed_differs(s: &fin_store::Store, branch: &str) {
    rusqlite::Connection::open(s.db_path())
        .unwrap()
        .execute(
            "INSERT INTO meta (key, value) VALUES (?1, '1')",
            [format!("seedDiffers.{branch}")],
        )
        .unwrap();
}
