//! The phased compaction step (`Store::tick_phased`, `Store::run_due_compaction_step_phased`):
//! its folder I/O (the `compaction/` listing, the fresh reads, the pack writes, the fences)
//! runs outside the store lock, so short calls answer meanwhile, and every delete is still
//! checked, with the lock, against the database as it is then.

use crate::integration_support;
use crate::ordering_support;
use crate::seed_support;

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use fin_store::lease::{FakeClock, MonoClock, Params};
use fin_store::storage_kind::StorageKind;
use fin_store::{
    CompactReport, MAIN, Store, StoreAccess, StoreError, TickOptions, TickPoint, TickReport,
};
use integration_support::diverge::freeze;
use integration_support::*;

const GRACE: Duration = Duration::from_secs(5);

/// Ticks that leave the heavy steps to the caller (as fin-node's do).
const LIGHT: TickOptions = TickOptions {
    backup: false,
    compaction: false,
};

/// A store behind a mutex, as fin-node keeps it; `None` once closed.
#[derive(Clone)]
struct Shared(Arc<Mutex<Option<Store>>>);

impl StoreAccess for Shared {
    fn with<R>(&mut self, f: impl FnOnce(&mut Store) -> R) -> Option<R> {
        self.0.lock().unwrap().as_mut().map(f)
    }
}

impl Shared {
    fn new(s: Store) -> Shared {
        Shared(Arc::new(Mutex::new(Some(s))))
    }

    /// The lock, if it can be had within 2 s: a compaction that holds it across its folder
    /// I/O fails the test instead of hanging it.
    fn guard(&self) -> MutexGuard<'_, Option<Store>> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match self.0.try_lock() {
                Ok(g) => return g,
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(e) => panic!("the store lock is held across compaction's folder I/O: {e}"),
            }
        }
    }

    fn call<R>(&self, f: impl FnOnce(&mut Store) -> R) -> R {
        f(self.guard().as_mut().expect("open"))
    }
}

type Ticked = Result<Option<TickReport>, StoreError>;

/// A polling tick of `s` with `opts`, on a thread of its own.
fn spawn_tick_with(e: &Env, s: &Shared, opts: TickOptions) -> JoinHandle<Ticked> {
    s.call(|st| st.poll_now_for_test());
    let (now, mut access) = (e.clock.now(), s.clone());
    thread::spawn(move || Store::tick_phased(&mut access, now, opts))
}

fn spawn_tick(e: &Env, s: &Shared) -> JoinHandle<Ticked> {
    spawn_tick_with(e, s, TickOptions::default())
}

fn compacted(t: JoinHandle<Ticked>) -> CompactReport {
    t.join().unwrap().unwrap().expect("the tick ran").compact
}

fn originals(dir: &Path) -> usize {
    segments(dir).iter().filter(|s| !s.2.header.pack).count()
}

fn packs(dir: &Path) -> usize {
    segments(dir).iter().filter(|s| s.2.header.pack).count()
}

fn manifests(dir: &Path) -> usize {
    fs::read_dir(dir.join(".finisher").join("compaction")).map_or(0, |rd| rd.count())
}

fn assert_verifies(s: &Shared) {
    let r = s.call(|s| s.verify());
    assert!(
        r.ok,
        "{:#?}",
        r.checks.iter().filter(|c| !c.ok).collect::<Vec<_>>()
    );
}

/// A holder (the real lease) with `n` one-record segments and a manifest past its grace.
fn manifest_past_grace(e: &Env, n: usize) -> Shared {
    let mut a = e.create("a");
    a.set_compaction_grace_for_test(GRACE);
    for i in 0..n {
        commit(
            &mut a,
            &format!("t{i}"),
            vec![asset(&format!("/m/{i}.mov"))],
        );
        assert_eq!(e.flush(&mut a), 1);
    }
    let r = a.compact(true).unwrap();
    assert_eq!((r.manifests.len(), r.replaced), (1, n as u32), "{r:?}");
    e.advance(GRACE.as_secs() + 1);
    Shared::new(a)
}

/// A fresh reader (another server) has every record.
fn assert_fresh_reader_has(e: &Env, head: u64) {
    let f = e.open("f");
    assert_eq!(f.head(MAIN), head);
    assert!(f.verify().ok);
}

#[test]
fn short_calls_answer_while_phase_two_reads_the_folder() {
    let e = env();
    let a = manifest_past_grace(&e, 3);
    let a1 = a.call(|s| tg(s, "a1"));
    let hooks = a.call(|s| s.tick_hooks());
    hooks.hang(TickPoint::CompactRead);
    let tick = spawn_tick(&e, &a);
    hooks.wait_hung();
    let (head, status) = a.call(|s| (s.head(MAIN), s.status()));
    assert_eq!(head, 3);
    assert_eq!(status.compaction.pending.len(), 1);
    assert_eq!(a.call(|s| commit(s, "t3", vec![insert(0, &a1)])).rev, 4);
    hooks.release();
    let r = compacted(tick);
    assert_eq!((r.finished.len(), r.deleted), (1, 3), "{r:?}");
    assert_eq!(
        (originals(&e.dir), packs(&e.dir), manifests(&e.dir)),
        (0, 1, 0)
    );
    assert_eq!(a.call(|s| e.flush(s)), 1);
    assert_verifies(&a);
    assert_fresh_reader_has(&e, 4);
}

#[test]
fn a_commit_while_deletes_are_held_is_kept() {
    let e = env();
    let a = manifest_past_grace(&e, 3);
    let a1 = a.call(|s| tg(s, "a1"));
    let hooks = a.call(|s| s.tick_hooks());
    hooks.hang(TickPoint::CompactDelete);
    let tick = spawn_tick(&e, &a);
    hooks.wait_hung();
    // Checked already, nothing deleted yet: a commit adds only an unexported row, which no
    // delete depends on; the deletes go on.
    assert_eq!(originals(&e.dir), 3);
    assert_eq!(a.call(|s| commit(s, "t3", vec![insert(0, &a1)])).rev, 4);
    hooks.release();
    let r = compacted(tick);
    assert_eq!((r.finished.len(), r.deleted), (1, 3), "{r:?}");
    assert_eq!(a.call(|s| e.flush(s)), 1);
    assert_verifies(&a);
    assert_fresh_reader_has(&e, 4);
}

#[test]
fn a_rebuild_during_the_unlocked_read_deletes_nothing() {
    let e = env();
    let a = manifest_past_grace(&e, 3);
    let hooks = a.call(|s| s.tick_hooks());
    hooks.hang(TickPoint::CompactRead);
    let tick = spawn_tick(&e, &a);
    hooks.wait_hung();
    // A long call replaces the database the read is to be checked against.
    a.call(|s| s.rebuild()).unwrap();
    hooks.release();
    let r = compacted(tick);
    assert_eq!(r.deleted, 0, "the overtaken step deletes nothing: {r:?}");
    assert!(r.abandoned.is_empty(), "nor abandons: {r:?}");
    assert_eq!(originals(&e.dir), 3);
    // Later steps check afresh and finish it.
    let mut deleted = 0;
    for _ in 0..3 {
        e.advance(GRACE.as_secs() + 1);
        deleted += a.call(|s| e.poll(s)).compact.deleted;
    }
    assert_eq!(deleted, 3);
    assert_eq!(originals(&e.dir), 0);
    assert_verifies(&a);
    assert_fresh_reader_has(&e, 3);
}

#[test]
fn an_explicit_compaction_during_the_unlocked_read_overtakes_it() {
    let e = env();
    let a = manifest_past_grace(&e, 3);
    let hooks = a.call(|s| s.tick_hooks());
    hooks.hang(TickPoint::CompactRead);
    let tick = spawn_tick(&e, &a);
    hooks.wait_hung();
    // `fin project compact` finishes the manifest meanwhile.
    let r = a.call(|s| s.compact(false)).unwrap();
    assert_eq!((r.finished.len(), r.deleted), (1, 3), "{r:?}");
    hooks.release();
    let r = compacted(tick);
    assert_eq!(r.deleted, 0, "{r:?}");
    assert!(r.abandoned.is_empty() && r.finished.is_empty(), "{r:?}");
    assert_eq!(a.call(|s| s.compaction_status().pending.len()), 0);
    assert_eq!(
        (originals(&e.dir), packs(&e.dir), manifests(&e.dir)),
        (0, 1, 0)
    );
    assert_verifies(&a);
    assert_fresh_reader_has(&e, 3);
}

#[test]
fn a_lease_change_while_deletes_are_held_stops_them() {
    let e = env();
    let a = manifest_past_grace(&e, 3);
    let hooks = a.call(|s| s.tick_hooks());
    hooks.hang(TickPoint::CompactDelete);
    let tick = spawn_tick(&e, &a);
    hooks.wait_hung();
    // The store's lease in force changes (as a takeover or a lost lease would make it): the
    // deletes checked under the old one must not run. This moves `io_gen` too, so the step
    // with the store stops them; the two tests below reach the lease checks alone.
    a.call(|s| s.set_test_lease(1, false));
    hooks.release();
    let r = compacted(tick);
    assert_eq!(r.deleted, 0, "{r:?}");
    assert_eq!((originals(&e.dir), manifests(&e.dir)), (3, 1));
}

/// Another server takes `main`'s lease record over (the next epoch), written into the folder
/// without going through the store: only a full lease check sees it.
fn take_over_lease_file(dir: &Path) {
    fin_store::lease::take_over_branch_record_for_test(&dir.join(".finisher"), MAIN);
}

#[test]
fn a_takeover_in_the_lease_file_while_deletes_are_held_stops_them() {
    let e = env();
    let a = manifest_past_grace(&e, 3);
    let hooks = a.call(|s| s.tick_hooks());
    hooks.hang(TickPoint::CompactDelete);
    let tick = spawn_tick(&e, &a);
    hooks.wait_hung();
    // Neither `io_gen` nor the store's lease moves: the unlocked full check before the
    // delete is the only thing that reads the folder's lease files.
    take_over_lease_file(&e.dir);
    hooks.release();
    let r = compacted(tick);
    assert!(r.skipped.is_some(), "{r:?}");
    assert_eq!(r.deleted, 0, "{r:?}");
    assert_eq!((originals(&e.dir), manifests(&e.dir)), (3, 1));
}

/// [`Shared`], but once armed, its next `with` first moves the clock past the lease's
/// self-fence: the lease is lost in memory between the unlocked full check before a delete
/// and the delete with the store, with no store call (so no `io_gen` change) between them.
struct SelfFencing {
    s: Shared,
    clock: Arc<FakeClock>,
    armed: Arc<AtomicBool>,
}

impl StoreAccess for SelfFencing {
    fn with<R>(&mut self, f: impl FnOnce(&mut Store) -> R) -> Option<R> {
        if self.armed.swap(false, Ordering::SeqCst) {
            let fence = Params::for_kind(StorageKind::Local).self_fence;
            self.clock.advance(fence + Duration::from_secs(1));
        }
        self.s.with(f)
    }
}

#[test]
fn a_lease_lost_in_memory_right_before_a_delete_stops_it() {
    let e = env();
    let a = manifest_past_grace(&e, 3);
    let hooks = a.call(|s| s.tick_hooks());
    hooks.hang(TickPoint::CompactDelete);
    let armed = Arc::new(AtomicBool::new(false));
    a.call(|s| s.poll_now_for_test());
    let mut access = SelfFencing {
        s: a.clone(),
        clock: e.clock.clone(),
        armed: armed.clone(),
    };
    let now = e.clock.now();
    let tick = thread::spawn(move || Store::tick_phased(&mut access, now, TickOptions::default()));
    hooks.wait_hung();
    // No heartbeat renews the lease once the clock moves.
    a.call(|s| freeze(s));
    // After the release: the full check (passes), then the store, then the delete's checks.
    armed.store(true, Ordering::SeqCst);
    hooks.release();
    let r = compacted(tick);
    assert!(!armed.load(Ordering::SeqCst), "the delete took the store");
    assert!(r.skipped.is_some(), "{r:?}");
    assert_eq!((originals(&e.dir), manifests(&e.dir)), (3, 1), "{r:?}");
}

#[test]
fn a_run_stopped_after_some_deletes_reports_them() {
    let e = env();
    let a = manifest_past_grace(&e, 3);
    let before = a.call(|s| s.compaction_status().last_run_ms);
    let dir = e.dir.clone();
    // The lease goes after the first delete: the fence before the second stops the run.
    a.call(|s| s.on_compaction_delete_for_test(Box::new(move |_| take_over_lease_file(&dir))));
    thread::sleep(Duration::from_millis(5));
    let r = compacted(spawn_tick(&e, &a));
    assert!(r.skipped.is_some() && r.finished.is_empty(), "{r:?}");
    assert_eq!(r.deleted, 1, "{r:?}");
    assert_eq!((originals(&e.dir), manifests(&e.dir)), (2, 1));
    let after = a.call(|s| s.compaction_status().last_run_ms);
    assert!(after > before, "the run did work: {before:?} → {after:?}");
}

#[test]
fn a_panic_in_the_unlocked_compaction_io_unwinds_outside_the_lock() {
    let e = env();
    let a = manifest_past_grace(&e, 3);
    let hooks = a.call(|s| s.tick_hooks());
    hooks.panic_at(TickPoint::CompactRead);
    let tick = spawn_tick(&e, &a);
    assert!(tick.join().is_err(), "the panic reaches the tick's caller");
    // Outside the lock: not poisoned, and nothing was deleted.
    assert_eq!(a.call(|s| s.head(MAIN)), 3);
    assert_eq!(originals(&e.dir), 3);
}

#[test]
fn a_light_tick_lists_manifests_and_a_due_step_reads_without_the_lock() {
    let e = env();
    let a = manifest_past_grace(&e, 3);
    let a1 = a.call(|s| tg(s, "a1"));
    let hooks = a.call(|s| s.tick_hooks());
    hooks.hang(TickPoint::CompactList);
    let tick = spawn_tick_with(&e, &a, LIGHT);
    hooks.wait_hung();
    assert_eq!(a.call(|s| s.head(MAIN)), 3);
    hooks.release();
    let r = tick.join().unwrap().unwrap().expect("the tick ran");
    assert_eq!(r.compact.deleted, 0, "the light tick deletes nothing");
    assert!(a.call(|s| s.due_work().compaction));
    // The due step, as fin-node runs it after the tick.
    hooks.hang(TickPoint::CompactRead);
    let mut access = a.clone();
    let step = thread::spawn(move || Store::run_due_compaction_step_phased(&mut access));
    hooks.wait_hung();
    assert_eq!(a.call(|s| commit(s, "t3", vec![insert(0, &a1)])).rev, 4);
    hooks.release();
    let r = step.join().unwrap().unwrap().expect("the step ran");
    assert_eq!((r.finished.len(), r.deleted), (1, 3), "{r:?}");
    assert!(!a.call(|s| s.due_work().compaction));
    assert_eq!(a.call(|s| e.flush(s)), 1);
    assert_verifies(&a);
    assert_fresh_reader_has(&e, 4);
}

#[test]
fn phase_one_writes_its_packs_without_the_lock() {
    let e = env();
    let mut a = e.create("a");
    a.set_test_lease(1, true);
    a.set_compaction_grace_for_test(GRACE);
    let n = fin_store::COMPACT_TRIGGER + 1;
    for i in 0..n {
        commit(
            &mut a,
            &format!("t{i}"),
            vec![asset(&format!("/m/{i}.mov"))],
        );
        // Fixed lease: the clock may jump (the export delay grows under churn).
        a.poll_now_for_test();
        a.tick_with(e.clock.now(), LIGHT).unwrap();
        e.clock.advance(Duration::from_secs(31));
        a.poll_now_for_test();
        a.tick_with(e.clock.now(), LIGHT).unwrap();
    }
    assert_eq!((originals(&e.dir), manifests(&e.dir)), (n, 0));
    let a = Shared::new(a);
    let a1 = a.call(|s| tg(s, "a1"));
    let hooks = a.call(|s| s.tick_hooks());
    hooks.hang(TickPoint::CompactWrite);
    let tick = spawn_tick(&e, &a);
    hooks.wait_hung();
    // Planned from the rows exported; a commit meanwhile is not in the pack.
    let rev = a.call(|s| commit(s, "late", vec![insert(0, &a1)])).rev;
    assert_eq!(rev, n as u64 + 1);
    hooks.release();
    let r = compacted(tick);
    assert_eq!((r.manifests.len(), r.packs_written), (1, 1), "{r:?}");
    assert_eq!(r.replaced as usize, n);
    assert_eq!(manifests(&e.dir), 1);
    e.clock.advance(GRACE + Duration::from_secs(1));
    let r = a.call(|s| e.poll(s)).compact;
    assert_eq!(r.deleted as usize, n, "{r:?}");
    assert_eq!(packs(&e.dir), 1);
    assert_verifies(&a);
}

/// A pack write parked before its fence when another project of the server id finds a twin
/// is not written: the fence checks the marker too (#523).
#[test]
fn phase_one_stops_at_the_fence_once_the_id_is_shared() {
    let e = env();
    let mut a = e.create("a");
    a.set_test_lease(1, true);
    a.set_compaction_grace_for_test(GRACE);
    let n = fin_store::COMPACT_TRIGGER + 1;
    for i in 0..n {
        commit(
            &mut a,
            &format!("t{i}"),
            vec![asset(&format!("/m/{i}.mov"))],
        );
        a.poll_now_for_test();
        a.tick_with(e.clock.now(), LIGHT).unwrap();
        e.clock.advance(Duration::from_secs(31));
        a.poll_now_for_test();
        a.tick_with(e.clock.now(), LIGHT).unwrap();
    }
    let id = a.server_id().to_string();
    let a = Shared::new(a);
    let hooks = a.call(|s| s.tick_hooks());
    hooks.hang(TickPoint::CompactWrite);
    let tick = spawn_tick(&e, &a);
    hooks.wait_hung();
    std::fs::write(e.data("a").join("server-id.shared"), format!("{id}\n")).unwrap();
    hooks.release();
    let r = compacted(tick);
    assert_eq!(r.packs_written, 0, "{r:?}");
    assert_eq!((packs(&e.dir), manifests(&e.dir)), (0, 0));
    // Held at the pack's fence, after its snapshot (#577 gives the snapshot a point of its
    // own): this is the per-pack fence.
    assert_eq!(seed_support::snapshots(&e.dir, MAIN).len(), 1);
}

/// #558: another project of the server id finding a twin while deletes are held stops them:
/// the delete's fences check the marker too (#523: the unlocked full check and the one with
/// the store), with no lease or `io_gen` change.
#[test]
fn a_twin_found_while_deletes_are_held_stops_them() {
    let e = env();
    let a = manifest_past_grace(&e, 3);
    let id = a.call(|s| s.server_id().to_string());
    let hooks = a.call(|s| s.tick_hooks());
    hooks.hang(TickPoint::CompactDelete);
    let tick = spawn_tick(&e, &a);
    hooks.wait_hung();
    fs::write(e.data("a").join("server-id.shared"), format!("{id}\n")).unwrap();
    hooks.release();
    let r = compacted(tick);
    assert_eq!(r.deleted, 0, "{r:?}");
    assert_eq!((originals(&e.dir), manifests(&e.dir)), (3, 1));
}

/// #577: a seed supersede parked before its fence when another project of the server id
/// finds a twin writes nothing: the fence between planning and writing stops it.
#[test]
fn a_supersede_fenced_out_before_its_write_writes_nothing() {
    let e = env();
    let mut a = e.create("a");
    seed_support::commits(&mut a, 6);
    e.flush(&mut a);
    let id = a.project_id().to_string();
    let hash = seed_support::tx_hash_at(a.db_path(), MAIN, 4);
    let at = seed_support::wrong(a.project_at(MAIN, 4).unwrap());
    seed_support::write_snapshot(&e.dir, &id, (MAIN, 4, &hash), &at, "x");
    // The names are listed again; `main` stays held throughout (bound: no idle release).
    let _bound = integration_support::bind_main(&a);
    e.advance_held(&a, 61);
    let server = a.server_id().to_string();
    let a = Shared::new(a);
    let hooks = a.call(|s| s.tick_hooks());
    hooks.hang(TickPoint::CompactSnapshotWrite);
    let tick = spawn_tick(&e, &a);
    hooks.wait_hung();
    fs::write(e.data("a").join("server-id.shared"), format!("{server}\n")).unwrap();
    hooks.release();
    let r = compacted(tick);
    assert!(r.skipped.is_some(), "{r:?}");
    assert_eq!(seed_support::snapshots(&e.dir, MAIN).len(), 1);
}

/// The packs in `segments/<branch>/`.
fn packs_on(e: &Env, branch: &str) -> usize {
    ordering_support::sorted_files(e, branch)
        .iter()
        .filter_map(|p| fin_store::segment::decode(&fs::read(p).ok()?).ok())
        .filter(|s| s.header.pack)
        .count()
}

/// U2 stage 3 Task 7: compaction checks the branch each write touches, and a branch the
/// ordering rule blocks (not caught up since its acquisition) is not among a run's until its
/// block lifts; the other branches compact meanwhile.
#[test]
fn a_branch_the_ordering_rule_blocks_is_not_compacted_until_caught_up() {
    let e = env();
    let mut a = e.create("a");
    let side = ordering_support::branch_from(&mut a, "mk", "side", MAIN);
    for i in 0..3 {
        ordering_support::on(&e, &mut a, &format!("m{i}"), MAIN);
        ordering_support::on(&e, &mut a, &format!("s{i}"), &side);
        e.flush(&mut a);
    }
    // Another server takes `side` and lets it go: A's next acquisition waits.
    a.release_for_test(&side);
    let mut s = e.open("s");
    assert!(s.acquire_for_test(&side));
    s.close().unwrap();
    assert!(a.acquire_for_test(&side));
    assert_eq!(
        a.read_only_for(&side),
        Some(fin_store::ReadOnlyReason::CatchingUp)
    );
    let r = a.compact(true).unwrap();
    assert_eq!(packs_on(&e, MAIN), 1, "main waits for side's block: {r:?}");
    assert_eq!(packs_on(&e, &side), 0, "compacted before catching up");
    e.advance(11);
    e.poll(&mut a);
    assert_eq!(a.read_only_for(&side), None);
    a.compact(true).unwrap();
    assert_eq!(packs_on(&e, &side), 1);
}
