//! The epoch floor across restarts (U2 stage 3 Task 13b; spec 4 §4.9.3 "Acquiring": `base`
//! includes "the last epoch this process held for it", review blocker 3). The database's
//! `lease_branches` row (Task 13a's `m0016`) remembers, per branch, how high this server's
//! epochs went, so a new process (an empty in-process registry) on a folder whose record, claims
//! and segments above some epoch are gone (deleted by hand, or not synced yet) still claims
//! above every epoch it used:
//!
//! - an acquisition claims above the row; the row is only raised, never lowered;
//! - a write's acquisition is raised inside the first write transaction at its epoch (visible
//!   exactly with that commit; a rolled-back or refused write leaves it to the next write);
//! - an acquisition no write follows (the restart shortcut, a takeover, a poll's) is raised in
//!   a small transaction of its own;
//! - a phased write's acquisition (the floor read in its folder phase, outside the store) is
//!   raised in its transaction, and a compaction run that starts under the epoch first raises it;
//! - the restart shortcut raises a branch it re-takes and releases at once, as one it keeps;
//! - a compaction run whose raise fails (an asked-for run or a tick's) writes nothing.

use crate::integration_support;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use fin_core::{CommittedTx, CoreError, Op, SCHEMA_VERSION, Tx};
use fin_store::lease::{LeaseState, MonoClock, names, record};
use fin_store::{BranchCreate, MAIN, PhaseStep, Store, StoreAccess, TickOptions};
use integration_support::{Env, asset, commit, env};
use rusqlite::Connection;

fn held(s: &Store, branch: &str) -> Option<u64> {
    match s.lease_state_of(branch) {
        LeaseState::Held { epoch } => Some(epoch),
        _ => None,
    }
}

/// `lease_branches`' row of `branch` in the database at `db`, read by another connection.
fn floor(db: &Path, branch: &str) -> Option<u64> {
    let c = Connection::open(db).unwrap();
    c.query_row(
        "SELECT epoch FROM lease_branches WHERE branch = ?1",
        [branch],
        |r| r.get(0),
    )
    .ok()
}

/// Sets the row of `branch` by hand (the store closed).
fn set_floor(db: &Path, branch: &str, epoch: u64) {
    let c = Connection::open(db).unwrap();
    c.execute(
        "INSERT INTO lease_branches (branch, epoch) VALUES (?1, ?2)
         ON CONFLICT (branch) DO UPDATE SET epoch = excluded.epoch",
        rusqlite::params![branch, epoch],
    )
    .unwrap();
}

fn tx(id: &str, branch: &str, base: u64, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: branch.into(),
        base_rev: base,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    }
}

fn try_once(s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) -> Result<CommittedTx, CoreError> {
    let base = s.head(branch);
    s.commit(tx(id, branch, base, ops)).map_err(CoreError::from)
}

/// A commit to `branch`, waiting out one `CATCHING_UP` (the ordering rule's wait).
fn on(e: &Env, s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) -> CommittedTx {
    match try_once(s, id, branch, ops.clone()) {
        Err(err) if err.details["reason"] == "CATCHING_UP" => {
            e.advance(11);
            e.poll(s);
            try_once(s, id, branch, ops).unwrap()
        }
        r => r.unwrap(),
    }
}

fn branch(s: &mut Store, tx_id: &str, name: &str) -> String {
    s.create_branch(BranchCreate {
        tx_id: tx_id.into(),
        author: "test".into(),
        name: Some(name.into()),
        from: MAIN.into(),
        at: None,
        dry_run: false,
        args_hash: None,
    })
    .unwrap()
    .branch
    .id
}

fn dot(e: &Env) -> PathBuf {
    e.dir.join(".finisher")
}

/// Every file in `leases/` goes (records, claims, beats: deleted by hand, or not synced yet).
fn forget_lease_files(e: &Env) {
    for f in fs::read_dir(dot(e).join(names::LEASES_DIR))
        .unwrap()
        .flatten()
    {
        fs::remove_file(f.path()).unwrap();
    }
}

/// Every segment of `branch` at `epoch` or above goes; the others stay.
fn forget_segments_from(e: &Env, branch: &str, epoch: u64) {
    let dir = dot(e).join("segments").join(branch);
    for f in fs::read_dir(dir).unwrap().flatten() {
        let seg = fin_store::segment::decode(&fs::read(f.path()).unwrap()).unwrap();
        if seg.header.epoch >= epoch {
            fs::remove_file(f.path()).unwrap();
        }
    }
}

/// A new process: the in-process registry knows nothing of this folder's leases.
fn new_process(e: &Env) {
    fin_store::lease::forget_process_for_test(&dot(e));
}

/// The headline case (review blocker 3): acquire `main` at 2, commit, release; a new process on
/// a folder whose record, claims and segments at 2 are gone acquires above 2.
#[test]
fn a_new_process_acquires_above_the_epochs_the_folder_forgot() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    e.flush(&mut a);
    let db = a.db_path().to_path_buf();
    a.close().unwrap();
    let mut a = e.open("a");
    on(&e, &mut a, "t1", MAIN, vec![asset("/m/1.mov")]);
    assert_eq!(held(&a, MAIN), Some(2));
    e.flush(&mut a);
    a.close().unwrap();
    assert_eq!(floor(&db, MAIN), Some(2), "raised by the write at 2");

    forget_lease_files(&e);
    forget_segments_from(&e, MAIN, 2);
    new_process(&e);
    let mut a = e.open("a");
    on(&e, &mut a, "t2", MAIN, vec![asset("/m/2.mov")]);
    assert_eq!(held(&a, MAIN), Some(3), "never epoch 2 again");
    assert_eq!(floor(a.db_path(), MAIN), Some(3));
}

/// The same for a branch other than `main`, which only its own row covers.
#[test]
fn a_branch_is_acquired_above_its_own_floor() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let side = branch(&mut a, "b0", "side");
    on(&e, &mut a, "s1", &side, vec![asset("/m/s1.mov")]);
    let first = held(&a, &side).unwrap();
    e.flush(&mut a);
    a.close().unwrap();
    let mut a = e.open("a");
    on(&e, &mut a, "s2", &side, vec![asset("/m/s2.mov")]);
    let second = held(&a, &side).unwrap();
    assert!(second > first);
    e.flush(&mut a);
    let db = a.db_path().to_path_buf();
    a.close().unwrap();
    assert_eq!(floor(&db, &side), Some(second));

    forget_lease_files(&e);
    forget_segments_from(&e, &side, second);
    new_process(&e);
    let mut a = e.open("a");
    on(&e, &mut a, "s3", &side, vec![asset("/m/s3.mov")]);
    assert_eq!(held(&a, &side), Some(second + 1));
}

/// The row is only raised: an acquisition claims above it however high it is (here above the
/// folder's own record), and the write at that epoch raises it to the epoch, never lower.
#[test]
fn an_acquisition_claims_above_the_row_and_the_row_is_never_lowered() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    e.flush(&mut a);
    let db = a.db_path().to_path_buf();
    a.close().unwrap();
    set_floor(&db, MAIN, 10);
    new_process(&e);
    let mut a = e.open("a");
    on(&e, &mut a, "t1", MAIN, vec![asset("/m/1.mov")]);
    assert_eq!(
        held(&a, MAIN),
        Some(11),
        "above the row, not the record's 1"
    );
    assert_eq!(floor(&db, MAIN), Some(11));
}

/// The row is raised inside the write's transaction: not at the acquisition, not before the
/// commit (another connection still reads the old row right before it), and a write rolled
/// back after its acquisition leaves it to the next write at the same epoch.
#[test]
fn the_row_is_raised_inside_the_first_write_transaction_at_each_new_epoch() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    e.flush(&mut a);
    let db = a.db_path().to_path_buf();
    a.close().unwrap();
    assert_eq!(floor(&db, MAIN), Some(1), "the creator's first write");
    let mut a = e.open("a");
    // Acquired at 2, then rolled back (as a crash before the commit would be).
    a.fail_next_commit_after_apply();
    let err = try_once(&mut a, "t1", MAIN, vec![asset("/m/1.mov")]).unwrap_err();
    assert_eq!(err.code, "TEST_FAULT", "{err:?}");
    assert_eq!(held(&a, MAIN), Some(2));
    assert_eq!(floor(&db, MAIN), Some(1), "rolled back with the write");
    // The next write at 2 raises it, in its transaction.
    let seen = Arc::new(Mutex::new(None));
    let (seen2, db2) = (seen.clone(), db.clone());
    a.before_next_commit_for_test(move || *seen2.lock().unwrap() = Some(floor(&db2, MAIN)));
    try_once(&mut a, "t1", MAIN, vec![asset("/m/1.mov")]).unwrap();
    assert_eq!(
        *seen.lock().unwrap(),
        Some(Some(1)),
        "not visible before the commit"
    );
    assert_eq!(floor(&db, MAIN), Some(2));
    try_once(&mut a, "t2", MAIN, vec![asset("/m/2.mov")]).unwrap();
    assert_eq!(floor(&db, MAIN), Some(2));
}

/// A write refused after its acquisition (`CATCHING_UP`: another server's record, so the
/// directory-cache wait) keeps the lease and writes nothing; its retry at the same epoch is the
/// first write transaction there, and raises the row.
#[test]
fn a_write_refused_after_its_acquisition_leaves_the_raise_to_the_next_write() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    e.flush(&mut a);
    let db = a.db_path().to_path_buf();
    a.close().unwrap();
    let mut b = e.open("b");
    on(&e, &mut b, "b1", MAIN, vec![asset("/m/b1.mov")]);
    e.flush(&mut b);
    b.close().unwrap();
    let mut a = e.open("a");
    let err = try_once(&mut a, "t1", MAIN, vec![asset("/m/1.mov")]).unwrap_err();
    assert_eq!(err.details["reason"], "CATCHING_UP", "{err:?}");
    assert_eq!(held(&a, MAIN), Some(3), "kept by a CATCHING_UP refusal");
    assert_eq!(floor(&db, MAIN), Some(1));
    e.advance(11);
    e.poll(&mut a);
    try_once(&mut a, "t1", MAIN, vec![asset("/m/1.mov")]).unwrap();
    assert_eq!(held(&a, MAIN), Some(3));
    assert_eq!(floor(&db, MAIN), Some(3));
}

/// The restart shortcut re-takes a branch with rows unexported at a fresh epoch and no write
/// follows: the row is raised at the open, in a transaction of its own. Its claim is above the
/// row too (here above our own record).
#[test]
fn the_restart_shortcut_claims_above_the_row_and_raises_it_at_once() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let side = branch(&mut a, "b0", "side");
    on(&e, &mut a, "s1", &side, vec![asset("/m/s1.mov")]);
    let first = held(&a, &side).unwrap();
    let db = a.db_path().to_path_buf();
    // `side` keeps a row unexported; the process dies (no close).
    on(&e, &mut a, "s2", &side, vec![asset("/m/s2.mov")]);
    drop(a);
    assert_eq!(floor(&db, &side), Some(first));
    new_process(&e);
    let a = e.open("a");
    let retaken = held(&a, &side).expect("re-taken: rows unexported");
    assert_eq!(retaken, first + 1);
    assert_eq!(
        floor(&db, &side),
        Some(retaken),
        "raised at the open, no write"
    );
    drop(a);

    set_floor(&db, &side, 20);
    new_process(&e);
    let a = e.open("a");
    assert_eq!(held(&a, &side), Some(21), "above the row, not our record's");
    assert_eq!(floor(&db, &side), Some(21));
}

/// A takeover is an acquisition no write follows: it claims above the row and raises it in a
/// transaction of its own.
#[test]
fn a_takeover_claims_above_the_row_and_raises_it_at_once() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    e.flush(&mut a);
    let db = a.db_path().to_path_buf();
    a.close().unwrap();
    let mut a = e.open("a");
    a.takeover(false).unwrap();
    assert_eq!(held(&a, MAIN), Some(2));
    assert_eq!(floor(&db, MAIN), Some(2), "raised by the takeover itself");
    a.close().unwrap();

    set_floor(&db, MAIN, 30);
    forget_lease_files(&e);
    new_process(&e);
    let mut a = e.open("a");
    a.takeover(false).unwrap();
    assert_eq!(held(&a, MAIN), Some(31));
    assert_eq!(floor(&db, MAIN), Some(31));
}

/// The store shared as fin-node shares it.
#[derive(Clone)]
struct Shared(Arc<Mutex<Store>>);

impl StoreAccess for Shared {
    fn with<R>(&mut self, f: impl FnOnce(&mut Store) -> R) -> Option<R> {
        Some(f(&mut self.0.lock().unwrap_or_else(|p| p.into_inner())))
    }
}

/// A project of server `a` whose branch `side` it has let go (its own released record: the
/// next write re-takes it with no wait) and the floor's database.
fn released_side(e: &Env) -> (Shared, String, PathBuf) {
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let side = branch(&mut a, "b0", "side");
    on(e, &mut a, "s1", &side, vec![asset("/m/s1.mov")]);
    e.flush(&mut a);
    a.release_for_test(&side);
    let db = a.db_path().to_path_buf();
    (Shared(Arc::new(Mutex::new(a))), side, db)
}

/// A phased write (Task 10) held at its fence, after its folder phase acquired `side`, runs on
/// its own thread; the returned sender lets it go on.
fn held_phased_write(
    shared: &Shared,
    side: &str,
) -> (
    mpsc::Sender<()>,
    thread::JoinHandle<Result<CommittedTx, CoreError>>,
) {
    let (reached_tx, reached) = mpsc::channel();
    let (go, go_rx) = mpsc::channel::<()>();
    shared
        .0
        .lock()
        .unwrap()
        .on_next_write_phase_for_test(PhaseStep::Fence, move || {
            let _ = reached_tx.send(());
            let _ = go_rx.recv();
        });
    let writer = {
        let (shared, side) = (shared.clone(), side.to_string());
        thread::spawn(move || {
            let mut access = shared.clone();
            let phase = Store::write_phase(&mut access, &[side.as_str()])
                .map_err(CoreError::from)?
                .expect("the store is there");
            let mut s = shared.0.lock().unwrap();
            let base = s.head(&side);
            s.write_in_phase(phase, |s| {
                s.commit(tx("w1", &side, base, vec![asset("/m/w.mov")]))
            })
            .map_err(CoreError::from)
        })
    };
    reached.recv().unwrap();
    (go, writer)
}

/// The floor is read in the write's folder phase (outside the store) and the raise waits for
/// its transaction: between the two the row is the old one, and the commit raises it.
#[test]
fn a_phased_write_raises_the_row_in_its_transaction() {
    let e = env();
    let (shared, side, db) = released_side(&e);
    let before = floor(&db, &side).unwrap();
    let (go, writer) = held_phased_write(&shared, &side);
    let epoch = held(&shared.0.lock().unwrap(), &side).expect("the phase acquired it");
    assert!(epoch > before);
    assert_eq!(
        floor(&db, &side),
        Some(before),
        "no raise outside the transaction"
    );
    drop(go);
    writer.join().unwrap().unwrap();
    assert_eq!(floor(&db, &side), Some(epoch));
}

/// A compaction run that starts while a phased write's acquisition waits for its transaction
/// works under that epoch (a snapshot or manifest carries it): it raises the row first.
#[test]
fn a_compaction_run_under_a_new_epoch_raises_the_row_first() {
    let e = env();
    let (shared, side, db) = released_side(&e);
    let before = floor(&db, &side).unwrap();
    let (go, writer) = held_phased_write(&shared, &side);
    let epoch = held(&shared.0.lock().unwrap(), &side).unwrap();
    assert_eq!(floor(&db, &side), Some(before));
    shared.0.lock().unwrap().compact(true).unwrap();
    assert_eq!(
        floor(&db, &side),
        Some(epoch),
        "raised before the run planned"
    );
    drop(go);
    writer.join().unwrap().unwrap();
    assert_eq!(floor(&db, &side), Some(epoch));
}

fn record_of(e: &Env, branch: &str) -> Option<record::BranchRecord> {
    let path = dot(e)
        .join(names::LEASES_DIR)
        .join(names::branch_record(branch));
    record::decode_branch(&fs::read(path).ok()?)
}

/// Files in `compaction/` (manifests).
fn manifests(e: &Env) -> usize {
    fs::read_dir(dot(e).join("compaction")).map_or(0, |rd| rd.count())
}

/// Review round 1, B1: the restart shortcut re-takes our own record of a branch with nothing
/// unexported at a fresh epoch and releases it at once; that epoch is raised too, so a new
/// process whose folder lost the files never writes a second record of ours at it.
#[test]
fn the_restart_shortcut_raises_the_row_for_a_branch_it_re_takes_and_releases() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let side = branch(&mut a, "b0", "side");
    on(&e, &mut a, "s1", &side, vec![asset("/m/s1.mov")]);
    let first = held(&a, &side).unwrap();
    e.flush(&mut a);
    let db = a.db_path().to_path_buf();
    // The process dies (no close): its record of `side` stays live, everything exported.
    drop(a);
    new_process(&e);
    let a = e.open("a");
    assert_eq!(
        held(&a, &side),
        None,
        "released at the open: nothing unexported"
    );
    let rec = record_of(&e, &side).unwrap();
    assert_eq!((rec.epoch, rec.released), (first + 1, true));
    assert_eq!(
        floor(&db, &side),
        Some(first + 1),
        "the released re-take's epoch"
    );
    drop(a);

    forget_lease_files(&e);
    new_process(&e);
    let mut a = e.open("a");
    on(&e, &mut a, "s2", &side, vec![asset("/m/s2.mov")]);
    assert_eq!(
        held(&a, &side),
        Some(first + 2),
        "never the re-take's epoch again"
    );
}

/// A store holding `main` and branch `side` with two segments, `side`'s lease let go.
fn side_with_two_segments(e: &Env) -> (Store, String) {
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let side = branch(&mut a, "b0", "side");
    e.flush(&mut a);
    for i in 1..=2 {
        on(
            e,
            &mut a,
            &format!("s{i}"),
            &side,
            vec![asset(&format!("/m/s{i}.mov"))],
        );
        assert_eq!(e.flush(&mut a), 1);
    }
    a.release_for_test(&side);
    (a, side)
}

/// Review round 1, B2: an asked-for run whose raise fails writes nothing (no pack, snapshot or
/// manifest at an epoch the row does not cover) and says why; the next run compacts.
#[test]
fn a_compaction_run_whose_raise_fails_writes_nothing() {
    let e = env();
    let (mut a, side) = side_with_two_segments(&e);
    let db = a.db_path().to_path_buf();
    let before = floor(&db, &side).unwrap();
    a.fail_floor_raises_for_test(true);
    let r = a.compact(true).unwrap();
    assert!(r.skipped.is_some(), "{r:?}");
    assert!(r.manifests.is_empty(), "{r:?}");
    assert_eq!(manifests(&e), 0);
    assert_eq!(floor(&db, &side), Some(before));

    a.fail_floor_raises_for_test(false);
    let r = a.compact(true).unwrap();
    assert_eq!(r.manifests.len(), 1, "{r:?}");
    let epoch = held(&a, &side).unwrap();
    assert!(epoch > before);
    assert_eq!(floor(&db, &side), Some(epoch));
}

/// The same for a run a tick starts (`Store::tick_phased`, phase 2 of a manifest past its
/// grace): refused while the raise fails, and raising the row first when it does not.
#[test]
fn a_ticks_compaction_run_raises_the_row_first_and_writes_nothing_without_it() {
    let e = env();
    let mut a = e.create("a");
    a.set_compaction_grace_for_test(Duration::from_secs(5));
    for i in 0..3 {
        commit(
            &mut a,
            &format!("t{i}"),
            vec![asset(&format!("/m/{i}.mov"))],
        );
        assert_eq!(e.flush(&mut a), 1);
    }
    let r = a.compact(true).unwrap();
    assert_eq!(r.manifests.len(), 1, "{r:?}");
    e.advance(6);
    // `main` at a new epoch whose raise failed: noted, not raised.
    let db = a.db_path().to_path_buf();
    a.release_for_test(MAIN);
    a.fail_floor_raises_for_test(true);
    assert!(a.acquire_for_test(MAIN));
    let epoch = held(&a, MAIN).unwrap();
    assert!(floor(&db, MAIN).unwrap() < epoch);
    let shared = Shared(Arc::new(Mutex::new(a)));
    let tick = |shared: &Shared| {
        shared.0.lock().unwrap().poll_now_for_test();
        let mut access = shared.clone();
        Store::tick_phased(&mut access, e.clock.now(), TickOptions::default())
            .unwrap()
            .expect("the tick ran")
            .compact
    };
    let r = tick(&shared);
    assert!(
        r.skipped.is_some() && r.finished.is_empty() && r.deleted == 0,
        "{r:?}"
    );
    assert_eq!(manifests(&e), 1);
    assert!(floor(&db, MAIN).unwrap() < epoch);

    shared.0.lock().unwrap().fail_floor_raises_for_test(false);
    let r = tick(&shared);
    assert_eq!(r.finished.len(), 1, "{r:?}");
    assert_eq!(floor(&db, MAIN), Some(epoch));
}

/// Review round 1 (optional): a raise in a transaction of its own runs under the store, so a
/// busy database fails it fast (not the store's 5 s wait); its note waits, and the next write
/// at that epoch raises it in its transaction.
#[test]
fn a_busy_database_fails_a_raise_fast_and_the_next_write_raises_it() {
    let e = env();
    let (mut a, side) = side_with_two_segments(&e);
    let db = a.db_path().to_path_buf();
    let before = floor(&db, &side).unwrap();
    let other = Connection::open(&db).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let started = std::time::Instant::now();
    assert!(a.acquire_for_test(&side));
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    let epoch = held(&a, &side).unwrap();
    other.execute_batch("ROLLBACK").unwrap();
    assert_eq!(floor(&db, &side), Some(before), "the busy raise failed");
    on(&e, &mut a, "s3", &side, vec![asset("/m/s3.mov")]);
    assert_eq!(held(&a, &side), Some(epoch));
    assert_eq!(floor(&db, &side), Some(epoch));
}

/// Review round 2 (optional 1): a raise of its own puts the connection's busy wait back after
/// its short one, so a later write still waits out another connection's write lock (here about
/// 1 s, above the raise's 250 ms) and commits instead of failing busy.
#[test]
fn a_raise_of_its_own_puts_the_busy_wait_back_for_later_writes() {
    let e = env();
    let (mut a, side) = side_with_two_segments(&e);
    let db = a.db_path().to_path_buf();
    // A standalone raise (an acquisition no write follows), then a write to the held branch.
    assert!(a.acquire_for_test(&side));
    let epoch = held(&a, &side).unwrap();
    assert_eq!(floor(&db, &side), Some(epoch), "raised on its own");
    let (locked_tx, locked) = mpsc::channel();
    let other = thread::spawn(move || {
        let c = Connection::open(&db).unwrap();
        c.execute_batch("BEGIN IMMEDIATE").unwrap();
        locked_tx.send(()).unwrap();
        thread::sleep(Duration::from_millis(1000));
        c.execute_batch("ROLLBACK").unwrap();
    });
    locked.recv().unwrap();
    try_once(&mut a, "s3", &side, vec![asset("/m/s3.mov")])
        .expect("the write waits out the lock (the connection's own busy wait)");
    other.join().unwrap();
    assert_eq!(held(&a, &side), Some(epoch));
}
