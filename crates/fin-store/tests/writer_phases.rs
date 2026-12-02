//! The lifted single writer, (a′) (U2 stage 3 Task 10; spec 4 §4.9.7 check 1, D1): a write runs
//! its folder phase (lease acquisition, D2's pass, the fence) through a [`StoreAccess`] handle,
//! taking the store only for the in-memory steps between, and then takes the store for one
//! IMMEDIATE transaction ([`Store::write_in_phase`]):
//!
//! - a write whose folder phase is held (inside its acquisition, its pass or its fence) holds no
//!   store: meanwhile a write to another branch commits, reads return and a tick runs;
//! - a read waits for a write's transaction, never for another write's folder phase;
//! - a lease lost after the folder phase is caught by the in-memory check inside the
//!   transaction (`LEASE_LOST`, `details.branch`), and the write is rolled back;
//! - a refusal the folder phase met is answered by the transaction without a second attempt;
//! - two phases of one unheld branch make one acquisition;
//! - N writers on M branches, the tick and reads: no deadlock, no missed commit.

use crate::integration_support;

use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use fin_core::{CommittedTx, CoreError, Op, SCHEMA_VERSION, Tx};
use fin_store::lease::{LeaseState, MonoClock};
use fin_store::{BranchCreate, MAIN, PhaseStep, Store, StoreAccess, TickOptions};
use integration_support::{Env, asset, commit, env};

/// The store shared as fin-node shares it: one mutex, every call through it.
#[derive(Clone)]
struct Shared(Arc<Mutex<Store>>);

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Store> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl StoreAccess for Shared {
    fn with<R>(&mut self, f: impl FnOnce(&mut Store) -> R) -> Option<R> {
        Some(f(&mut self.lock()))
    }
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

/// A write as fin-node runs it: the folder phase through `shared`, then one transaction.
fn phased_commit(
    shared: &Shared,
    id: &str,
    branch: &str,
    ops: Vec<Op>,
) -> Result<CommittedTx, CoreError> {
    let mut access = shared.clone();
    let phase = Store::write_phase(&mut access, &[branch])
        .map_err(CoreError::from)?
        .expect("the store is there");
    let mut s = shared.lock();
    let base = s.head(branch);
    s.write_in_phase(phase, |s| s.commit(tx(id, branch, base, ops)))
        .map_err(CoreError::from)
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

fn held(s: &Store, branch: &str) -> Option<u64> {
    match s.lease_state_of(branch) {
        LeaseState::Held { epoch } => Some(epoch),
        _ => None,
    }
}

/// A project of server `a` with `main` written and a branch `side` whose lease it let go (its
/// own released record: the next write re-takes it with no wait, so D2's pass runs at once).
fn released_side(e: &Env) -> (Shared, String) {
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let side = branch(&mut a, "b0", "side");
    e.flush(&mut a);
    a.release_for_test(&side);
    assert_eq!(held(&a, &side), None);
    (Shared(Arc::new(Mutex::new(a))), side)
}

/// Runs `f` on its own thread; panics if it does not finish within `secs` (a deadlock).
fn within<T: Send + 'static>(secs: u64, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(Duration::from_secs(secs))
        .expect("finished in time (no deadlock)")
}

/// Holds the next write's folder phase at `step` until the returned sender is dropped or sent
/// to; the receiver hears when the phase has reached it.
fn hold(s: &mut Store, step: PhaseStep) -> (mpsc::Sender<()>, mpsc::Receiver<()>) {
    let (reached_tx, reached) = mpsc::channel();
    let (go, go_rx) = mpsc::channel::<()>();
    s.on_next_write_phase_for_test(step, move || {
        let _ = reached_tx.send(());
        let _ = go_rx.recv();
    });
    (go, reached)
}

fn the_folder_phase_holds_no_store_at(step: PhaseStep) {
    let e = env();
    let (shared, side) = released_side(&e);
    let (go, reached) = hold(&mut shared.lock(), step);
    let writer = {
        let (shared, side) = (shared.clone(), side.clone());
        thread::spawn(move || phased_commit(&shared, "w1", &side, vec![asset("/m/w1.mov")]))
    };
    reached
        .recv_timeout(Duration::from_secs(10))
        .unwrap_or_else(|_| panic!("the phase reached {step:?}"));
    // The phase is held at `step`: the store is free.
    let other = {
        let shared = shared.clone();
        within(10, move || {
            phased_commit(&shared, "m1", MAIN, vec![asset("/m/m1.mov")])
        })
    };
    assert!(
        other.is_ok(),
        "a write to another branch commits: {other:?}"
    );
    let read = {
        let shared = shared.clone();
        within(10, move || {
            shared.lock().snapshot(MAIN).map(|(rev, _)| rev).unwrap()
        })
    };
    assert_eq!(read, 2, "a read returns");
    let status = {
        let shared = shared.clone();
        within(10, move || shared.lock().status().project_id)
    };
    assert!(!status.is_empty(), "status returns");
    let ticked = {
        let mut shared = shared.clone();
        let now = e.clock.now();
        within(10, move || {
            Store::tick_phased(&mut shared, now, TickOptions::default()).map(|r| r.is_some())
        })
    };
    assert!(ticked.unwrap(), "a tick runs");
    drop(go);
    let w = within(10, move || writer.join().unwrap());
    let w = w.unwrap_or_else(|err| panic!("the held write commits: {err:?}"));
    assert_eq!(w.rev, 3, "after the branch's first record (rev 2)");
    assert!(
        held(&shared.lock(), &side).is_some(),
        "acquired by the phase"
    );
}

#[test]
fn a_write_held_inside_its_acquisition_holds_no_store() {
    the_folder_phase_holds_no_store_at(PhaseStep::Acquire);
}

#[test]
fn a_write_held_inside_its_d2_pass_holds_no_store() {
    the_folder_phase_holds_no_store_at(PhaseStep::Pass);
}

#[test]
fn a_write_held_inside_its_fence_holds_no_store() {
    the_folder_phase_holds_no_store_at(PhaseStep::Fence);
}

#[test]
fn a_read_waits_for_a_transaction_and_not_for_another_writes_folder_phase() {
    let e = env();
    let (shared, side) = released_side(&e);
    // Write 1 (`main`) is held inside its transaction, right before the SQLite commit.
    let (in_txn_tx, in_txn) = mpsc::channel();
    let (end_txn, end_txn_rx) = mpsc::channel::<()>();
    shared.lock().before_next_commit_for_test(move || {
        let _ = in_txn_tx.send(());
        let _ = end_txn_rx.recv();
    });
    let w1 = {
        let shared = shared.clone();
        thread::spawn(move || phased_commit(&shared, "m1", MAIN, vec![asset("/m/m1.mov")]))
    };
    in_txn.recv_timeout(Duration::from_secs(10)).unwrap();
    // Write 2 (`side`) starts its folder phase meanwhile: it waits for the store (write 1's
    // transaction) only for its in-memory steps, and is then held inside its fence.
    let (go2, reached2) = {
        // The hook is set through the store, which write 1 holds: set it from a thread that
        // waits for it, then start write 2 from there.
        let shared2 = shared.clone();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let pair = hold(&mut shared2.lock(), PhaseStep::Fence);
            let _ = tx.send(pair);
        });
        // Not before write 1's transaction ends: the store is write 1's.
        assert!(
            rx.recv_timeout(Duration::from_millis(200)).is_err(),
            "write 1 holds the store"
        );
        let reader = {
            let shared = shared.clone();
            thread::spawn(move || {
                let t = Instant::now();
                let rev = shared.lock().head(MAIN);
                (rev, t.elapsed())
            })
        };
        thread::sleep(Duration::from_millis(100));
        drop(end_txn);
        let (rev, waited) = within(10, move || reader.join().unwrap());
        assert_eq!(rev, 2, "the read sees write 1's commit");
        assert!(
            waited >= Duration::from_millis(50),
            "it waited for the transaction"
        );
        rx.recv_timeout(Duration::from_secs(10)).unwrap()
    };
    assert!(within(10, move || w1.join().unwrap()).is_ok());
    let w2 = {
        let (shared, side) = (shared.clone(), side.clone());
        thread::spawn(move || phased_commit(&shared, "w2", &side, vec![asset("/m/w2.mov")]))
    };
    reached2.recv_timeout(Duration::from_secs(10)).unwrap();
    // Write 2 is in its folder phase: a read does not wait for it.
    let quick = {
        let shared = shared.clone();
        within(10, move || {
            let t = Instant::now();
            let _ = shared.lock().head(MAIN);
            t.elapsed()
        })
    };
    assert!(quick < Duration::from_secs(1), "the read waited {quick:?}");
    drop(go2);
    assert!(within(10, move || w2.join().unwrap()).is_ok());
}

#[test]
fn another_branchs_acquisition_between_the_phases_does_not_refuse_the_write() {
    let e = env();
    let (shared, side) = released_side(&e);
    let other = {
        let mut s = shared.lock();
        let b = branch(&mut s, "b1", "other");
        s.release_for_test(&b);
        b
    };
    // Write 1's phase on `side` acquires and lifts the block; then `other` is acquired (by
    // another write's phase, held right after its acquisition): the block is armed again.
    let mut access = shared.clone();
    let phase = Store::write_phase(&mut access, &[side.as_str()])
        .unwrap()
        .unwrap();
    let (go, reached) = hold(&mut shared.lock(), PhaseStep::Pass);
    let w2 = {
        let (shared, other) = (shared.clone(), other.clone());
        thread::spawn(move || phased_commit(&shared, "w2", &other, vec![asset("/m/w2.mov")]))
    };
    reached.recv_timeout(Duration::from_secs(10)).unwrap();
    let mut s = shared.lock();
    let base = s.head(&side);
    let w1 = s
        .write_in_phase(phase, |s| {
            s.commit(tx("w1", &side, base, vec![asset("/m/w1.mov")]))
        })
        .map_err(CoreError::from);
    drop(s);
    drop(go);
    assert!(w1.is_ok(), "{w1:?}");
    assert!(within(10, move || w2.join().unwrap()).is_ok());
}

#[test]
fn a_lease_lost_after_the_folder_phase_rolls_the_write_back() {
    let e = env();
    let (shared, side) = released_side(&e);
    let mut access = shared.clone();
    let phase = Store::write_phase(&mut access, &[side.as_str()])
        .unwrap()
        .unwrap();
    let mut s = shared.lock();
    assert!(held(&s, &side).is_some());
    // Between the phases another server takes the record over and a full check sees it.
    let fence = fin_store::lease::authority::HeldLease::fence(s.lease_of(&side).unwrap());
    fin_store::lease::take_over_branch_record_for_test(&e.dir.join(".finisher"), &side);
    let _ = fence.check();
    let base = s.head(&side);
    let err = s
        .write_in_phase(phase, |s| {
            s.commit(tx("w1", &side, base, vec![asset("/m/w1.mov")]))
        })
        .map(|_| ())
        .map_err(CoreError::from)
        .unwrap_err();
    assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
    assert_eq!(err.details["reason"], "LEASE_LOST", "{err:?}");
    assert_eq!(err.details["branch"], side.as_str(), "{err:?}");
    assert_eq!(s.head(&side), base, "rolled back");
}

#[test]
fn a_lease_lost_inside_the_transaction_rolls_the_write_back() {
    let e = env();
    let (shared, side) = released_side(&e);
    let mut access = shared.clone();
    let phase = Store::write_phase(&mut access, &[side.as_str()])
        .unwrap()
        .unwrap();
    let mut s = shared.lock();
    let fence = fin_store::lease::authority::HeldLease::fence(s.lease_of(&side).unwrap());
    let dot = e.dir.join(".finisher");
    let b = side.clone();
    s.before_next_lease_check_for_test(move || {
        fin_store::lease::take_over_branch_record_for_test(&dot, &b);
        let _ = fence.check();
    });
    let base = s.head(&side);
    let err = s
        .write_in_phase(phase, |s| {
            s.commit(tx("w1", &side, base, vec![asset("/m/w1.mov")]))
        })
        .map(|_| ())
        .map_err(CoreError::from)
        .unwrap_err();
    assert_eq!(err.details["reason"], "LEASE_LOST", "{err:?}");
    assert_eq!(err.details["branch"], side.as_str(), "{err:?}");
    assert_eq!(s.head(&side), base, "rolled back");
}

#[test]
fn a_refusal_the_folder_phase_met_is_answered_without_another_attempt() {
    let e = env();
    let (shared, side) = released_side(&e);
    // Another server holds `side` now.
    let mut b = e.open("b");
    e.take_branch(&mut b, &side);
    let mut access = shared.clone();
    let phase = Store::write_phase(&mut access, &[side.as_str()])
        .unwrap()
        .unwrap();
    let mut s = shared.lock();
    let attempts = s.lease_looks_for_test().1;
    let base = s.head(&side);
    let err = s
        .write_in_phase(phase, |s| {
            s.commit(tx("w1", &side, base, vec![asset("/m/w1.mov")]))
        })
        .map(|_| ())
        .map_err(CoreError::from)
        .unwrap_err();
    assert_eq!(err.details["reason"], "LEASE_HELD", "{err:?}");
    assert_eq!(err.details["branch"], side.as_str(), "{err:?}");
    assert_eq!(
        s.lease_looks_for_test().1,
        attempts,
        "no attempt under the store lock"
    );
}

#[test]
fn two_phases_of_one_unheld_branch_make_one_acquisition() {
    let e = env();
    let (shared, side) = released_side(&e);
    let (go, reached) = hold(&mut shared.lock(), PhaseStep::Acquire);
    let first = {
        let (shared, side) = (shared.clone(), side.clone());
        thread::spawn(move || phased_commit(&shared, "w1", &side, vec![asset("/m/w1.mov")]))
    };
    reached.recv_timeout(Duration::from_secs(10)).unwrap();
    // The first phase's attempt is counted when it begins.
    let attempts = shared.lock().lease_looks_for_test().1;
    // The second phase waits for the first's acquisition instead of attempting again.
    let second = {
        let (shared, side) = (shared.clone(), side.clone());
        thread::spawn(move || phased_commit(&shared, "w2", &side, vec![asset("/m/w2.mov")]))
    };
    thread::sleep(Duration::from_millis(100));
    drop(go);
    let first = within(10, move || first.join().unwrap()).unwrap();
    let second = within(10, move || second.join().unwrap()).unwrap();
    // Not serial on one branch without finisherd's branch lock: either may commit first.
    let mut revs = [first.rev, second.rev];
    revs.sort();
    assert_eq!(revs, [3, 4]);
    let s = shared.lock();
    assert_eq!(s.lease_looks_for_test().1, attempts, "one acquisition");
    assert!(held(&s, &side).is_some());
}

#[test]
fn n_writers_on_m_branches_with_the_tick_and_reads_never_deadlock_or_miss_a_commit() {
    const WRITERS: usize = 6;
    const COMMITS: usize = 15;
    let e = env();
    let (shared, side) = released_side(&e);
    let other = {
        let mut s = shared.lock();
        let b = branch(&mut s, "b1", "other");
        s.release_for_test(&b);
        b
    };
    let branches = [MAIN.to_string(), side, other];
    let before: u64 = {
        let s = shared.lock();
        branches.iter().map(|b| s.head(b)).sum()
    };
    // Each branch's own lock, as finisherd's: branch lock → store, never the other way.
    let locks: Arc<Vec<Mutex<()>>> = Arc::new(branches.iter().map(|_| Mutex::new(())).collect());
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let ticker = {
        let (mut shared, stop, clock) = (shared.clone(), stop.clone(), e.clock.clone());
        thread::spawn(move || {
            while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                let _ = Store::tick_phased(&mut shared, clock.now(), TickOptions::default());
                thread::sleep(Duration::from_millis(2));
            }
        })
    };
    let reader = {
        let (shared, stop) = (shared.clone(), stop.clone());
        thread::spawn(move || {
            while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                let _ = shared.lock().snapshot(MAIN);
                thread::sleep(Duration::from_millis(1));
            }
        })
    };
    let writers: Vec<_> = (0..WRITERS)
        .map(|w| {
            let (shared, locks, branches) = (shared.clone(), locks.clone(), branches.clone());
            thread::spawn(move || {
                for i in 0..COMMITS {
                    let k = (w + i) % branches.len();
                    let _b = locks[k].lock().unwrap();
                    let id = format!("w{w}-{i}");
                    let mut tries = 0;
                    loop {
                        match phased_commit(
                            &shared,
                            &id,
                            &branches[k],
                            vec![asset(&format!("/m/{id}.mov"))],
                        ) {
                            Ok(_) => break,
                            Err(err) if err.details["reason"] == "CATCHING_UP" && tries < 200 => {
                                tries += 1;
                                thread::sleep(Duration::from_millis(5));
                            }
                            Err(err) => panic!("{id}: {err:?}"),
                        }
                    }
                }
            })
        })
        .collect();
    within(120, move || {
        for w in writers {
            w.join().unwrap();
        }
    });
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    ticker.join().unwrap();
    reader.join().unwrap();
    let s = shared.lock();
    let records: u64 = branches.iter().map(|b| s.head(b)).sum();
    assert_eq!(
        records,
        before + (WRITERS * COMMITS) as u64,
        "no missed commit"
    );
}

mod gate {
    //! A refused phased write lets go of what its own acquisitions armed only (review round 1,
    //! B1): a wait another acquisition armed after its phase began survives the refusal.

    use std::fs;

    use fin_core::Link;
    use fin_core::record::LogPos;
    use fin_store::ReadOnlyReason;
    use fin_store::lease::names;
    use rusqlite::Connection;

    use super::*;

    /// A device hash no folder here claims.
    const FOREIGN: &str = "f00dfeedf00dfeedf00dfeedf00dfeedf00dfeedf00dfeedf00dfeedf00dfeed";

    fn try_once(s: &mut Store, id: &str, branch: &str) -> Result<CommittedTx, CoreError> {
        let base = s.head(branch);
        s.commit(tx(id, branch, base, vec![asset(&format!("/m/{id}.mov"))]))
            .map_err(CoreError::from)
    }

    /// A commit by server `s`, waiting out the ordering rule once.
    fn commit_on(e: &Env, s: &mut Store, id: &str, branch: &str) {
        if try_once(s, id, branch).is_err() {
            e.advance(11);
            e.poll(s);
            try_once(s, id, branch).unwrap();
        }
    }

    /// Server `b` writes a branch `phone` that `a` (open, not polled since) has not imported,
    /// and its lease files go: `a`'s acquisition of it waits for the folder (CATCHING_UP).
    /// Then `b` holds `main`. `phone`'s id.
    fn phone_and_b_holds_main(e: &Env) -> String {
        let mut b = e.open("b");
        let p = branch(&mut b, "mk-phone", "phone");
        commit_on(e, &mut b, "p1", &p);
        e.flush(&mut b);
        b.close().unwrap();
        for f in fs::read_dir(e.dir.join(".finisher").join(names::LEASES_DIR)).unwrap() {
            let f = f.unwrap().path();
            if f.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(p.as_str())
            {
                fs::remove_file(f).unwrap();
            }
        }
        let mut b = e.open("b");
        commit_on(e, &mut b, "bm", MAIN);
        // `b` stays open (holding `main`) for the test: leaked on purpose.
        std::mem::forget(b);
        p
    }

    /// Holds the next phase at its acquisition; meanwhile `phone` is acquired (armed: a wait),
    /// then the phase goes on and its write runs `write` (to be refused). `phone` is still
    /// `CATCHING_UP` after.
    fn refused_keeps_the_wait(
        shared: &Shared,
        phone: &str,
        targets: Vec<String>,
        write: impl FnOnce(&mut Store) -> Result<usize, fin_store::StoreError> + Send + 'static,
        refused: &str,
    ) {
        assert_eq!(shared.lock().read_only_for(MAIN), None, "open before");
        let (go, reached) = hold(&mut shared.lock(), PhaseStep::Acquire);
        let writer = {
            let shared = shared.clone();
            thread::spawn(move || -> Result<usize, CoreError> {
                let mut access = shared.clone();
                let t: Vec<&str> = targets.iter().map(String::as_str).collect();
                let phase = Store::write_phase(&mut access, &t)
                    .map_err(CoreError::from)?
                    .expect("the store is there");
                let mut s = shared.lock();
                s.write_in_phase(phase, write).map_err(CoreError::from)
            })
        };
        reached.recv_timeout(Duration::from_secs(10)).unwrap();
        {
            let mut s = shared.lock();
            assert!(s.acquire_for_test(phone));
            assert_eq!(
                s.read_only_for(phone),
                Some(ReadOnlyReason::CatchingUp),
                "armed"
            );
        }
        drop(go);
        let err = within(10, move || writer.join().unwrap()).unwrap_err();
        assert_eq!(err.details["reason"], refused, "{err:?}");
        assert_eq!(
            shared.lock().read_only_for(phone),
            Some(ReadOnlyReason::CatchingUp),
            "the wait phone's acquisition armed survives the refusal"
        );
    }

    #[test]
    fn a_refused_set_does_not_reopen_a_gate_armed_after_its_phase_began() {
        let e = env();
        let x = {
            let mut a = e.create("a");
            commit(&mut a, "t0", vec![asset("/m/0.mov")]);
            let x = branch(&mut a, "mkx", "x");
            e.flush(&mut a);
            a.close().unwrap();
            x
        };
        let a = e.open("a");
        let p = phone_and_b_holds_main(&e);
        let shared = Shared(Arc::new(Mutex::new(a)));
        let set = vec![MAIN.to_string(), x.clone()];
        let rounds = vec![set.clone()];
        refused_keeps_the_wait(
            &shared,
            &p,
            set,
            move |s| s.write_set_for_test("ws", &[MAIN, &x], &rounds),
            "LEASE_HELD",
        );
    }

    /// `(seq, txHash)` of `branch`'s head.
    fn head_pos(s: &Store, branch: &str) -> LogPos {
        let c = Connection::open(s.db_path()).unwrap();
        let (seq, hash): (i64, String) = c
            .query_row(
                "SELECT seq, tx_hash FROM txs WHERE branch = ?1 ORDER BY seq DESC LIMIT 1",
                [branch],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        LogPos {
            seq: seq as u64,
            hash,
        }
    }

    #[test]
    fn a_write_refused_remote_owner_does_not_reopen_a_gate_armed_after_its_phase_began() {
        let e = env();
        let mut a = e.create("a");
        commit(&mut a, "t0", vec![asset("/m/0.mov")]);
        let one = branch(&mut a, "mk-one", "one");
        // `one` handed to a device no folder here claims: local writes are `REMOTE_OWNER`.
        let at = head_pos(&a, &one);
        let link = Link::BranchSet {
            branch_id: one.clone(),
            name: None,
            archived: None,
            recovers: None,
            appender: Some(FOREIGN.into()),
            from: Some(a.device_hash_for_test()),
            at: Some(at),
        };
        a.append_link_for_test("tr", &one, link).unwrap();
        e.flush(&mut a);
        a.release_for_test(&one);
        a.release_for_test(MAIN);
        let p = phone_and_b_holds_main(&e);
        let shared = Shared(Arc::new(Mutex::new(a)));
        let target = one.clone();
        refused_keeps_the_wait(
            &shared,
            &p,
            vec![one.clone()],
            move |s| {
                let base = s.head(&target);
                s.commit(tx("w1", &target, base, vec![asset("/m/w1.mov")]))
                    .map(|c| c.rev as usize)
            },
            "REMOTE_OWNER",
        );
    }

    /// Review round 2 (L1): another write armed and undid its own arming (refused, restored Open)
    /// while this write's phase was held; this write is then refused too. Nothing is held after,
    /// so nothing waits: the gate should be open again (as `release_lost` opens it with nothing held).
    #[test]
    fn two_refused_writes_leave_no_gate_pending_with_nothing_held() {
        let e = env();
        let (x, y) = {
            let mut a = e.create("a");
            commit(&mut a, "t0", vec![asset("/m/0.mov")]);
            let x = branch(&mut a, "mkx", "x");
            let y = branch(&mut a, "mky", "y");
            e.flush(&mut a);
            a.close().unwrap();
            (x, y)
        };
        let a = e.open("a");
        let _p = phone_and_b_holds_main(&e);
        let shared = Shared(Arc::new(Mutex::new(a)));
        assert_eq!(shared.lock().read_only_for(&x), None, "open before");
        let (go, reached) = hold(&mut shared.lock(), PhaseStep::Acquire);
        let writer = {
            let (shared, x) = (shared.clone(), x.clone());
            thread::spawn(move || -> Result<usize, CoreError> {
                let mut access = shared.clone();
                let phase = Store::write_phase(&mut access, &[MAIN, x.as_str()])
                    .map_err(CoreError::from)?
                    .expect("the store is there");
                let rounds = vec![vec![MAIN.to_string(), x.clone()]];
                let mut s = shared.lock();
                s.write_in_phase(phase, |s| s.write_set_for_test("w1", &[MAIN, &x], &rounds))
                    .map_err(CoreError::from)
            })
        };
        reached.recv_timeout(Duration::from_secs(10)).unwrap();
        {
            // W2, under the store, while W1's phase is held: acquires y, refused LEASE_HELD.
            let mut s = shared.lock();
            let rounds = vec![vec![MAIN.to_string(), y.clone()]];
            let err = CoreError::from(
                s.write_set_for_test("w2", &[MAIN, &y], &rounds)
                    .unwrap_err(),
            );
            assert_eq!(err.details["reason"], "LEASE_LOST", "{err:?}");
        }
        drop(go);
        let err = within(10, move || writer.join().unwrap()).unwrap_err();
        assert_eq!(err.details["reason"], "LEASE_HELD", "{err:?}");
        let mut s = shared.lock();
        for _ in 0..3 {
            e.advance(11);
            e.poll(&mut s);
        }
        assert!(s.held_branches_for_test().is_empty(), "nothing held");
        assert_eq!(
            s.read_only_for(&x),
            None,
            "nothing held, nothing waits: no CATCHING_UP"
        );
    }
}

#[test]
fn the_tick_does_not_attempt_a_branch_a_phase_is_acquiring() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let side = branch(&mut a, "b0", "side");
    e.flush(&mut a);
    // A row of `side` left unexported, its lease let go: every poll tries to take it.
    let base = a.head(&side);
    a.commit(tx("u1", &side, base, vec![asset("/m/u1.mov")]))
        .unwrap();
    a.release_for_test(&side);
    let shared = Shared(Arc::new(Mutex::new(a)));
    let (go, reached) = hold(&mut shared.lock(), PhaseStep::Acquire);
    let writer = {
        let (shared, side) = (shared.clone(), side.clone());
        thread::spawn(move || phased_commit(&shared, "w1", &side, vec![asset("/m/w1.mov")]))
    };
    reached.recv_timeout(Duration::from_secs(10)).unwrap();
    let attempts = shared.lock().lease_looks_for_test().1;
    e.poll(&mut shared.lock());
    {
        let s = shared.lock();
        assert_eq!(
            s.lease_looks_for_test().1,
            attempts,
            "the poll made no attempt"
        );
        assert_eq!(held(&s, &side), None, "nothing in force but the phase's");
    }
    drop(go);
    let w = within(10, move || writer.join().unwrap()).unwrap();
    assert_eq!(w.rev, 4);
    let s = shared.lock();
    assert_eq!(
        s.lease_looks_for_test().1,
        attempts,
        "the phase's attempt only"
    );
    assert!(held(&s, &side).is_some());
}

#[test]
fn a_lease_lost_at_the_phases_fence_is_acquired_again_in_the_phase_not_under_the_store() {
    let e = env();
    let (shared, side) = released_side(&e);
    // The phase acquires `side`; at its fence another server has taken the record over.
    let dot = e.dir.join(".finisher");
    let (b, sh) = (side.clone(), shared.clone());
    shared
        .lock()
        .on_next_write_phase_for_test(PhaseStep::Fence, move || {
            let fence = {
                let s = sh.lock();
                fin_store::lease::authority::HeldLease::fence(s.lease_of(&b).unwrap())
            };
            fin_store::lease::take_over_branch_record_for_test(&dot, &b);
            let _ = fence.check();
        });
    let mut access = shared.clone();
    let before = shared.lock().lease_looks_for_test().1;
    let phase = Store::write_phase(&mut access, &[side.as_str()])
        .unwrap()
        .unwrap();
    let mut s = shared.lock();
    let attempts = s.lease_looks_for_test().1;
    assert_eq!(
        attempts,
        before + 2,
        "the acquisition and, after the loss, one more"
    );
    let base = s.head(&side);
    let err = s
        .write_in_phase(phase, |s| {
            s.commit(tx("w1", &side, base, vec![asset("/m/w1.mov")]))
        })
        .map(|_| ())
        .map_err(CoreError::from)
        .unwrap_err();
    // Held by the server that took it over: answered from the phase's attempt.
    assert_eq!(err.details["reason"], "LEASE_HELD", "{err:?}");
    assert_eq!(err.details["branch"], side.as_str(), "{err:?}");
    assert_eq!(
        s.lease_looks_for_test().1,
        attempts,
        "no attempt under the store"
    );
    assert_eq!(s.head(&side), base);
}

#[test]
fn a_full_pass_applied_after_an_inline_pass_keeps_what_the_inline_pass_verified() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let side = branch(&mut a, "b0", "side");
    e.flush(&mut a);
    a.release_for_test(&side);
    a.release_for_test(MAIN);
    let mut b = e.open("b");
    e.take_branch(&mut b, MAIN);
    let shared = Shared(Arc::new(Mutex::new(a)));
    // A tick of `a` stops between its scan and its apply (its cache snapshot is older).
    let hooks = shared.lock().tick_hooks();
    hooks.hang(fin_store::TickPoint::ImportRead);
    let ticker = {
        let mut shared = shared.clone();
        let now = e.clock.now();
        thread::spawn(move || {
            shared.lock().poll_now_for_test();
            Store::tick_phased(&mut shared, now, TickOptions::default()).map(|_| ())
        })
    };
    hooks.wait_hung();
    // Meanwhile `b` exports a segment of `main`, and a write of `a` to `side` runs its inline
    // pass over `side`'s chain (`main` included): it verifies that segment.
    let base = b.head(MAIN);
    b.commit(tx("bm", MAIN, base, vec![asset("/m/bm.mov")]))
        .unwrap();
    e.flush(&mut b);
    let new: Vec<String> = std::fs::read_dir(e.dir.join(".finisher/segments").join(MAIN))
        .unwrap()
        .map(|f| f.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    let _ = phased_commit(&shared, "w1", &side, vec![asset("/m/w1.mov")]);
    let cached = |s: &Store| {
        let keys = s.scanner_paths_for_test();
        new.iter()
            .filter(|n| keys.iter().any(|k| k.ends_with(n.as_str())))
            .count()
    };
    let before = cached(&shared.lock());
    assert_eq!(
        before,
        new.len(),
        "the inline pass verified every segment of main"
    );
    hooks.release();
    within(10, move || ticker.join().unwrap()).unwrap();
    assert_eq!(
        cached(&shared.lock()),
        before,
        "the full pass's older snapshot replaced nothing the inline pass verified"
    );
}

mod split_pass {
    //! The phase's inline pass runs split (plan / read without the store / finish): a verdict
    //! read before a change is not used after it (review round 3, S1).

    use super::*;

    #[test]
    fn a_block_armed_again_while_the_pass_reads_is_not_lifted_by_it() {
        let e = env();
        let (shared, side) = released_side(&e);
        let mut b = e.open("b");
        let (go, reached) = hold(&mut shared.lock(), PhaseStep::Pass);
        let writer = {
            let (shared, side) = (shared.clone(), side.clone());
            thread::spawn(move || phased_commit(&shared, "w1", &side, vec![asset("/m/w1.mov")]))
        };
        reached.recv_timeout(Duration::from_secs(10)).unwrap();
        // While the pass reads: `side` goes, another server takes and releases it, and it is
        // taken again, now with the directory-cache wait (another writer's record). No tick.
        shared.lock().release_for_test(&side);
        assert!(b.acquire_for_test(&side));
        b.release_for_test(&side);
        {
            let mut s = shared.lock();
            assert!(s.acquire_for_test(&side));
            assert_eq!(
                s.read_only_for(&side),
                Some(fin_store::ReadOnlyReason::CatchingUp),
                "armed with its wait"
            );
        }
        drop(go);
        let err = within(10, move || writer.join().unwrap()).unwrap_err();
        assert_eq!(err.details["reason"], "CATCHING_UP", "{err:?}");
        assert_eq!(err.details["branch"], side.as_str(), "{err:?}");
        assert!(
            err.details["retryAfterMs"].as_u64().unwrap() > 0,
            "the wait is still due: {err:?}"
        );
    }

    #[test]
    fn a_pass_overtaken_while_it_reads_runs_again_and_lifts_the_block() {
        let e = env();
        let (shared, side) = released_side(&e);
        let other = {
            let mut s = shared.lock();
            let o = branch(&mut s, "b1", "other");
            s.release_for_test(&o);
            o
        };
        let (go, reached) = hold(&mut shared.lock(), PhaseStep::Pass);
        let start = shared.lock().inline_passes_for_test();
        let writer = {
            let (shared, side) = (shared.clone(), side.clone());
            thread::spawn(move || phased_commit(&shared, "w1", &side, vec![asset("/m/w1.mov")]))
        };
        reached.recv_timeout(Duration::from_secs(10)).unwrap();
        // While the pass reads, another acquisition (`other`, with its own inline pass) changes
        // what it read against: its verdict is void. No tick.
        let besides = {
            let mut s = shared.lock();
            let before = s.inline_passes_for_test();
            assert!(s.acquire_for_test(&other));
            s.inline_passes_for_test() - before
        };
        drop(go);
        let w = within(10, move || writer.join().unwrap()).unwrap();
        assert_eq!(w.rev, 3, "committed: the second pass lifted the block");
        let phase = shared.lock().inline_passes_for_test() - start - besides;
        assert_eq!(phase, 2, "the phase's pass ran twice");
    }
}
