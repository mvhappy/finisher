//! #629 for branch leases (spec §3.5 "The folder released is the folder acquired"): every
//! release (the holder's, a let-go's, an idle one) and every mend of our own torn record runs at
//! the `.finisher` folder the lease was acquired in, found again before its write and before its
//! post-write claim re-check; its record is read and written, and its claims listed, through
//! that folder's handle on Unix (`openat`), so a folder put at the path, even a copy naming our
//! server id and epoch, is never released, and another project's folder swapped in (or a link
//! put at `leases/`) is never written.
//!
//! Leases are taken through the folder authority on a temp folder, with a [`FakeClock`] that
//! moves only when a test advances it; the beat thread polls every 2 ms of real time, so a test
//! waits for what it expects, never sleeps for it.

#[path = "integration_support/move_folder.rs"]
mod move_folder;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use fin_store::lease::activity::Activity;
use fin_store::lease::authority::{
    FolderLeaseAuthority, HeldLease, Holder, LeaseAuthority, LeaseScope,
};
use fin_store::lease::branch::BranchLease;
use fin_store::lease::record::{self, BranchRecord};
use fin_store::lease::scheduler::Handle;
use fin_store::lease::{FakeClock, LostKind, Params, names};
use fin_store::storage_kind::StorageKind;
use move_folder::move_folder;
use tempfile::TempDir;

const PROJECT: &str = "01jprojectprojectprojectpr";
const PROJECT_Q: &str = "01jprojecqprojecqprojecqpr";
const ME: &str = "01jserveraserveraserveraaa";
const OTHER: &str = "01jserverbserverbserverbbb";
const RUN_B: &str = "01jrunbrunbrunbrunbrunbbbb";

/// Where a folder moved away from its path is found by its handle (`lease::folder`).
const FOUND_BY_HANDLE: bool = cfg!(any(target_os = "linux", target_os = "macos"));

fn s(n: u64) -> Duration {
    Duration::from_secs(n)
}

struct Env {
    tmp: TempDir,
    /// The project folder `P`, and its `.finisher`.
    p: PathBuf,
    dot: PathBuf,
    c: Arc<FakeClock>,
    a: FolderLeaseAuthority,
    beat: Duration,
    /// This test's process run: the registry's and the tables' answers are process-wide, and
    /// tests run in parallel in one process.
    run: String,
}

fn authority(dot: &Path, c: &Arc<FakeClock>, project: &str, run: &str) -> FolderLeaseAuthority {
    let params = Params {
        clock: c.clone(),
        poll: Duration::from_millis(2),
        ..Params::for_kind(StorageKind::Local)
    };
    FolderLeaseAuthority::new(dot, params)
        .for_project(project)
        .with_run(run)
}

/// `name/.finisher/leases/` in `tmp`: the project folder and its `.finisher`.
fn project(tmp: &Path, name: &str) -> (PathBuf, PathBuf) {
    let p = tmp.join(name);
    let dot = p.join(".finisher");
    fs::create_dir_all(dot.join(names::LEASES_DIR)).unwrap();
    (p, dot)
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let (p, dot) = project(tmp.path(), "P");
    let c = FakeClock::new();
    static RUNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let run = format!("01jrun{:020}", RUNS.fetch_add(1, Ordering::SeqCst));
    let a = authority(&dot, &c, PROJECT, &run);
    let beat = Params::for_kind(StorageKind::Local).heartbeat;
    Env {
        tmp,
        p,
        dot,
        c,
        a,
        beat,
        run,
    }
}

fn take(a: &FolderLeaseAuthority, who: Holder) -> Box<dyn HeldLease> {
    a.contender(&LeaseScope::Branch("main".into()), &who)
        .try_acquire(&mut || Ok(0))
        .unwrap()
}

fn table(l: &dyn HeldLease) -> Arc<Handle> {
    l.as_any()
        .downcast_ref::<BranchLease>()
        .unwrap()
        .scheduler()
        .clone()
}

fn branch(l: &dyn HeldLease) -> &BranchLease {
    l.as_any().downcast_ref::<BranchLease>().unwrap()
}

fn record_path(dot: &Path) -> PathBuf {
    dot.join(names::LEASES_DIR)
        .join(names::branch_record("main"))
}

fn rec(dot: &Path) -> BranchRecord {
    record::decode_branch(&fs::read(record_path(dot)).unwrap()).unwrap()
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &to.join(e.file_name()));
        } else {
            fs::copy(e.path(), to.join(e.file_name())).unwrap();
        }
    }
}

fn eventually(what: &str, f: impl Fn() -> bool) {
    let until = std::time::Instant::now() + s(5);
    while !f() {
        assert!(std::time::Instant::now() < until, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

impl Env {
    /// `main` taken by this server, with `activity`, and its table's first beat done.
    fn take(&self, activity: &Activity) -> (Box<dyn HeldLease>, Arc<Handle>) {
        let l = take(&self.a, Holder::new(ME).with_activity(activity));
        let t = table(&*l);
        assert!(t.wait_attempts(1) >= 1);
        (l, t)
    }

    fn away(&self) -> PathBuf {
        self.tmp.path().join("away")
    }

    fn away_dot(&self) -> PathBuf {
        self.away().join(".finisher")
    }

    /// The project folder renamed away and a copy of it (made now, our record in it) put at
    /// its path: the copy's record bytes.
    fn copy_put_at_the_path(&self) -> Vec<u8> {
        let copy = self.tmp.path().join("copy");
        copy_dir(&self.p, &copy);
        move_folder(&self.p, self.away()).unwrap();
        move_folder(&copy, &self.p).unwrap();
        fs::read(record_path(&self.dot)).unwrap()
    }

    /// The project folder renamed away and another project's folder `Q`, its `main` held by
    /// another server, put at its path: that lease and its record (for the tests of the moved
    /// folder found through its handle, Linux and macOS).
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn other_project_at_the_path(&self) -> (Box<dyn HeldLease>, BranchRecord) {
        move_folder(&self.p, self.away()).unwrap();
        let (_, qdot) = project(self.tmp.path(), "Q");
        let b = authority(&qdot, &self.c, PROJECT_Q, RUN_B);
        let theirs = take(&b, Holder::new(OTHER).with_activity(&Activity::new()));
        move_folder(self.tmp.path().join("Q"), &self.p).unwrap();
        let r = rec(&self.dot);
        (theirs, r)
    }

    /// Beats (up to `n`) until `done`: the table stops beating once it holds nothing.
    fn beats_until(&self, t: &Handle, n: u32, done: impl Fn() -> bool) {
        for _ in 0..n {
            if done() {
                return;
            }
            let k = t.beats() + t.failed_beats();
            self.c.advance(self.beat);
            t.wait_attempts(k + 1);
            // That beat's own step 5 (its releases at this clock), however late this looks:
            // it may have run, and emptied the table, already (#859).
            t.wait_step_after_attempt(k + 1);
        }
    }

    /// `P` renamed away and `Q` put at its path by the table's next release, right before its
    /// write (after its looks): whether that has run.
    fn swap_before_the_next_release_write(&self, t: &Handle) -> Arc<AtomicBool> {
        let swapped = Arc::new(AtomicBool::new(false));
        let (p, q, away, done) = (
            self.p.clone(),
            self.tmp.path().join("Q"),
            self.away(),
            swapped.clone(),
        );
        t.before_next_release_write(move || {
            move_folder(&p, &away).unwrap();
            move_folder(&q, &p).unwrap();
            done.store(true, Ordering::SeqCst);
        });
        swapped
    }

    /// Waits for the swap, then for one more beat: the release that ran it has ended (step 5
    /// runs after the beat, on the same thread).
    fn release_attempted(&self, t: &Handle, swapped: &AtomicBool) {
        eventually("the release reaches its write", || {
            swapped.load(Ordering::SeqCst)
        });
        let k = t.beats() + t.failed_beats();
        self.c.advance(self.beat);
        t.wait_attempts(k + 1);
    }

    /// Advances the clock one beat and waits for it.
    fn beat(&self, t: &Handle) {
        let n = t.beats() + t.failed_beats();
        self.c.advance(self.beat);
        assert!(t.wait_attempts(n + 1) > n, "no beat");
    }
}

/// Our own record torn as our own write landing in part (every byte ours or ours released).
fn torn_ours(mine: &BranchRecord) -> Vec<u8> {
    let released = BranchRecord {
        released: true,
        ..mine.clone()
    };
    let (old, new) = (
        record::encode_branch(mine),
        record::encode_branch(&released),
    );
    let cut = old.iter().zip(&new).position(|(o, n)| o != n).unwrap() + 1;
    let mut torn = old.to_vec();
    torn[..cut].copy_from_slice(&new[..cut]);
    assert!(
        record::decode_branch(&torn).is_none(),
        "the mix must not decode"
    );
    torn
}

// --- the holder's release --------------------------------------------------------------------

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_holder_release_of_a_swapped_folder_reaches_the_folder_acquired() {
    let e = env();
    let (l, _t) = e.take(&Activity::new());
    let (theirs, newcomer) = e.other_project_at_the_path();
    assert!(
        l.check().is_err(),
        "a fence at the path sees another record"
    );
    assert!(l.release(), "released through the folder acquired");
    let r = rec(&e.away_dot());
    assert!(r.released, "{r:?}");
    assert_eq!(r.epoch, 1);
    assert_eq!(rec(&e.dot), newcomer, "untouched");
    drop(theirs);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_holder_release_of_a_removed_folder_lands_where_it_went() {
    let e = env();
    let (l, _t) = e.take(&Activity::new());
    move_folder(&e.p, e.away()).unwrap();
    assert!(l.release());
    assert!(rec(&e.away_dot()).released);
    assert!(!e.p.exists(), "nothing made at the old path");
}

#[test]
fn a_holder_release_never_releases_a_copy_put_at_the_path() {
    let e = env();
    let (l, t) = e.take(&Activity::new());
    let copied = e.copy_put_at_the_path();
    let released = l.release();
    assert_eq!(
        fs::read(record_path(&e.dot)).unwrap(),
        copied,
        "the copy untouched"
    );
    assert_eq!(released, FOUND_BY_HANDLE);
    assert_eq!(rec(&e.away_dot()).released, FOUND_BY_HANDLE);
    // Not left to the table either: nothing is written at the path later.
    eventually("its entry leaves the table", || t.held() == 0);
    assert_eq!(
        fs::read(record_path(&e.dot)).unwrap(),
        copied,
        "still untouched"
    );
}

#[test]
fn a_holder_lease_lost_in_its_own_folder_never_releases_after_the_folder_moves() {
    let e = env();
    let (l, _t) = e.take(&Activity::new());
    let other = names::own_id(PROJECT, OTHER);
    let theirs = BranchRecord::new(&other, RUN_B, 7, &other, 0);
    fin_store::fsio::write_in_place(&record_path(&e.dot), &record::encode_branch(&theirs)).unwrap();
    assert!(l.check().is_err());
    move_folder(&e.p, e.away()).unwrap();
    assert!(!l.release());
    assert_eq!(rec(&e.away_dot()), theirs, "untouched");
}

#[test]
fn a_moved_holder_lease_past_its_self_fence_deadline_never_releases() {
    let e = env();
    let (l, _t) = e.take(&Activity::new());
    move_folder(&e.p, e.away()).unwrap();
    branch(&*l).fail_heartbeats(u32::MAX);
    e.c.advance(s(21));
    assert!(!l.release());
    assert!(!rec(&e.away_dot()).released);
}

#[test]
fn a_holder_lease_released_idle_never_releases_again_after_its_folder_moved() {
    // Lost for another reason (released idle) before the move: the release writes nothing.
    let e = env();
    let (l, t) = e.take(&Activity::new());
    e.beats_until(&t, 8, || l.state().lost_kind().is_some());
    eventually("the idle release", || rec(&e.dot).released);
    eventually("the lease learns it", || l.state().lost_kind().is_some());
    assert_eq!(l.state().lost_kind(), Some(LostKind::IdleReleased));
    let other = names::own_id(PROJECT, OTHER);
    let theirs = BranchRecord::new(&other, RUN_B, 2, &other, 0);
    fin_store::fsio::write_in_place(&record_path(&e.dot), &record::encode_branch(&theirs)).unwrap();
    move_folder(&e.p, e.away()).unwrap();
    assert!(!l.release());
    assert_eq!(rec(&e.away_dot()), theirs, "untouched");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_holder_release_failing_in_a_moved_folder_is_not_retried_at_the_path() {
    // Its retries would look at the path: the lease is lost instead, its record left held
    // (stale in time), and the copy at the path never released.
    let e = env();
    let (l, t) = e.take(&Activity::new());
    let copied = e.copy_put_at_the_path();
    // Keyed by the path the handle names (the real one, links resolved).
    fin_store::lease::fail_branch_record_writes_for_test(
        &fs::canonicalize(e.away_dot())
            .unwrap()
            .join(names::LEASES_DIR),
        "main",
        1,
    );
    assert!(!l.release());
    eventually("its entry leaves the table", || t.held() == 0);
    assert_eq!(t.released(), 0, "nothing released by the table");
    assert_eq!(
        fs::read(record_path(&e.dot)).unwrap(),
        copied,
        "the copy untouched"
    );
    assert!(!rec(&e.dot).released);
    assert!(!rec(&e.away_dot()).released, "the put-back left it held");
}

// --- a let-go release --------------------------------------------------------------------------

#[test]
fn a_let_go_release_never_releases_a_copy_put_at_the_path() {
    let e = env();
    let (l, t) = e.take(&Activity::new());
    let copied = e.copy_put_at_the_path();
    drop(l);
    eventually("the let-go release", || t.held() == 0);
    assert_eq!(
        fs::read(record_path(&e.dot)).unwrap(),
        copied,
        "the copy untouched"
    );
    assert!(!rec(&e.dot).released, "the copy at the path was released");
    assert_eq!(rec(&e.away_dot()).released, FOUND_BY_HANDLE);
}

#[test]
fn a_let_go_release_never_writes_into_a_folder_swapped_in_before_its_write() {
    let e = env();
    let (l, t) = e.take(&Activity::new());
    let qdot = e.tmp.path().join("Q").join(".finisher");
    fs::create_dir_all(qdot.join(names::LEASES_DIR)).unwrap();
    let b = authority(&qdot, &e.c, PROJECT_Q, RUN_B);
    // Bound: never idle-released itself while the clock runs.
    let busy = Activity::new();
    let _bound = busy.bind();
    let other = take(&b, Holder::new(OTHER).with_activity(&busy));
    let theirs = rec(&qdot);
    let swapped = e.swap_before_the_next_release_write(&t);
    drop(l);
    e.release_attempted(&t, &swapped);
    assert_eq!(
        rec(&e.dot),
        theirs,
        "another project's record was overwritten"
    );
    assert_eq!(rec(&e.away_dot()).epoch, 1, "ours, wherever it went");
    drop(other);
}

// --- an idle release -------------------------------------------------------------------------

#[test]
fn an_idle_release_never_releases_a_copy_put_at_the_path() {
    let e = env();
    let (l, t) = e.take(&Activity::new());
    let copied = e.copy_put_at_the_path();
    // The path no longer reaches the folder acquired (#401): the next pass loses the lease, as
    // a folder moved away with nothing at its path, before any idle window ends.
    e.beat(&t);
    eventually("the pass loses it", || l.state().lost_kind().is_some());
    assert_eq!(l.state().lost_kind(), Some(LostKind::Evidence));
    assert_eq!(t.held(), 0, "its entry left the table");
    assert_eq!(
        fs::read(record_path(&e.dot)).unwrap(),
        copied,
        "the copy untouched"
    );
    // No idle release runs for it: held where it went until stale.
    assert!(!rec(&e.away_dot()).released);
}

#[test]
fn an_idle_release_never_writes_into_a_folder_swapped_in_before_its_write() {
    let e = env();
    let (l, t) = e.take(&Activity::new());
    let qdot = e.tmp.path().join("Q").join(".finisher");
    fs::create_dir_all(qdot.join(names::LEASES_DIR)).unwrap();
    let b = authority(&qdot, &e.c, PROJECT_Q, RUN_B);
    // Bound: never idle-released itself while the clock runs.
    let busy = Activity::new();
    let _bound = busy.bind();
    let other = take(&b, Holder::new(OTHER).with_activity(&busy));
    let theirs = rec(&qdot);
    let swapped = e.swap_before_the_next_release_write(&t);
    e.beats_until(&t, 7, || swapped.load(Ordering::SeqCst));
    e.release_attempted(&t, &swapped);
    assert_eq!(
        rec(&e.dot),
        theirs,
        "another project's record was overwritten"
    );
    assert_eq!(rec(&e.away_dot()).epoch, 1, "ours, wherever it went");
    drop(l);
    drop(other);
}

// --- the mend of our own torn record ---------------------------------------------------------

#[test]
fn a_torn_record_in_a_copy_at_the_path_is_never_mended() {
    let e = env();
    let (_l, t) = e.take(&Activity::new());
    let mine = rec(&e.dot);
    e.copy_put_at_the_path();
    let torn = torn_ours(&mine);
    fin_store::fsio::write_in_place(&record_path(&e.dot), &torn).unwrap();
    e.beat(&t);
    e.beat(&t);
    assert_eq!(
        fs::read(record_path(&e.dot)).unwrap(),
        torn,
        "the copy's record untouched"
    );
    assert_eq!(rec(&e.away_dot()), mine, "the folder acquired untouched");
}

#[test]
fn a_fence_never_trusts_a_copy_of_our_folder_put_at_the_path() {
    // #401: the copy's record names our device hash, run and epoch, so the record alone passes
    // it; the path no longer reaches the folder acquired, which is evidence.
    let e = env();
    let (l, t) = e.take(&Activity::new());
    let copied = e.copy_put_at_the_path();
    let lost = l.check().unwrap_err();
    assert!(!lost.transient, "{lost:?}");
    assert!(lost.reason.contains("no longer the folder"), "{lost:?}");
    assert_eq!(t.held(), 0, "its entry left the table");
    // The holder's release still runs at the folder acquired, where it went.
    assert_eq!(l.release(), FOUND_BY_HANDLE);
    assert_eq!(rec(&e.away_dot()).released, FOUND_BY_HANDLE);
    assert_eq!(
        fs::read(record_path(&e.dot)).unwrap(),
        copied,
        "the copy untouched"
    );
}

// --- what this process knows of its own leases (#631) ----------------------------------------
//
// The in-process registry is about the folder acquired, not the path: another folder put at
// that path never inherits a lease's "held here" or "stopped here". A record naming our device
// hash and this very run is this process's own write wherever it is found, so with no live
// lease of it left here it is re-taken at once (U2 stage 3 Task 5a; finisherd #32).

impl Env {
    fn try_take(&self) -> Result<Box<dyn HeldLease>, fin_store::lease::LeaseState> {
        self.a
            .contender(
                &LeaseScope::Branch("main".into()),
                &Holder::new(ME).with_activity(&Activity::new()),
            )
            .try_acquire(&mut || Ok(0))
    }

    /// `main` taken with rows unexported, then dropped: let go, left unreleased (stopped here).
    fn stopped(&self) -> Arc<Handle> {
        let busy = Activity::new();
        busy.set_unexported(true);
        let (l, t) = self.take(&busy);
        drop(l);
        eventually("its entry leaves the table", || t.held() == 0);
        assert!(!rec(&self.dot).released);
        t
    }

    /// The project folder renamed away and a new one put at its path (its `leases/` made).
    fn swap_in_a_new_folder(&self) {
        move_folder(&self.p, self.away()).unwrap();
        fs::create_dir_all(self.dot.join(names::LEASES_DIR)).unwrap();
    }
}

fn held_elsewhere(r: Result<Box<dyn HeldLease>, fin_store::lease::LeaseState>) {
    match r {
        Err(fin_store::lease::LeaseState::HeldElsewhere { .. }) => {}
        Err(other) => panic!("expected HeldElsewhere, got {other:?}"),
        Ok(l) => panic!("expected HeldElsewhere, acquired epoch {}", l.epoch()),
    }
}

#[test]
fn a_stopped_lease_gives_no_shortcut_to_another_runs_record_at_its_path() {
    // Folder X held at epoch 1 and stopped. Folder Y, put at the same path, holds a record of
    // our device hash at epoch 1 under another run (another process of this server, or a copy
    // it made): judged like anyone's, not re-taken at once.
    let e = env();
    let _t = e.stopped();
    e.swap_in_a_new_folder();
    let me = names::own_id(PROJECT, ME);
    let theirs = BranchRecord::new(&me, RUN_B, 1, &me, 0);
    fs::write(record_path(&e.dot), record::encode_branch(&theirs)).unwrap();
    held_elsewhere(e.try_take());
    assert_eq!(rec(&e.dot), theirs, "untouched");
}

#[test]
fn a_same_run_copy_at_the_path_after_the_original_stopped_is_re_taken_at_once_at_a_fresh_epoch() {
    // A copy of folder X (our record, this run, epoch 1) put at its path once X's lease
    // stopped: this process wrote that record and no lease of it lives here, so it is re-taken
    // at once, at a fresh epoch, never trusted as held.
    let e = env();
    let busy = Activity::new();
    busy.set_unexported(true);
    let (l, t) = e.take(&busy);
    let copy = e.tmp.path().join("copy");
    copy_dir(&e.p, &copy);
    drop(l);
    eventually("its entry leaves the table", || t.held() == 0);
    let ours = fs::read(record_path(&e.dot)).unwrap();
    move_folder(&e.p, e.away()).unwrap();
    move_folder(&copy, &e.p).unwrap();
    assert_eq!(
        fs::read(record_path(&e.dot)).unwrap(),
        ours,
        "the copy names our epoch 1"
    );
    let l = e.try_take().expect("re-taken at once");
    assert_eq!(l.epoch(), 2);
    assert_eq!(rec(&e.dot).epoch, 2);
    assert!(!rec(&e.away_dot()).released, "the original left as it was");
    assert_eq!(rec(&e.away_dot()).epoch, 1);
}

#[test]
fn a_lease_stopping_never_marks_another_folders_lease_at_its_path_stopped() {
    // Folder X held at epoch 1; folder Y put at the path and held by this process at the
    // same epoch 1 (`forget_process_for_test` stands in for epochs that coincide). X's lease
    // stopping leaves Y's live here: a second acquisition on Y finds it held, never a leftover.
    let e = env();
    let busy = Activity::new();
    busy.set_unexported(true);
    let (x, _tx) = e.take(&busy);
    e.swap_in_a_new_folder();
    fin_store::lease::forget_process_for_test(&e.dot);
    let (y, _ty) = e.take(&Activity::new());
    assert_eq!((x.epoch(), y.epoch()), (1, 1));
    drop(x);
    held_elsewhere(e.try_take());
    assert_eq!(y.check(), Ok(1), "Y's lease still holds");
    assert!(record_path(&e.away_dot()).exists());
}

#[test]
fn a_stopped_lease_is_re_taken_at_once_in_the_same_folder() {
    let e = env();
    let _t = e.stopped();
    // No wait for staleness: the record is ours, from this process, in this very folder.
    assert_eq!(e.try_take().unwrap().epoch(), 2);
}

#[test]
fn a_live_lease_still_holds_its_own_folder() {
    let e = env();
    let (_l, _t) = e.take(&Activity::new());
    held_elsewhere(e.try_take());
}

#[test]
fn a_stopped_lease_reached_through_a_renamed_parent_is_re_taken_at_once() {
    // The very folder (same inode) through a renamed parent: the registry, keyed by path and
    // identity, does not know it there, but the record names this run and no table of this
    // process holds it, so it is this process's leftover (Task 5a), re-taken at a fresh epoch.
    let e = env();
    let _t = e.stopped();
    let q = e.tmp.path().join("Q");
    move_folder(&e.p, &q).unwrap();
    let a = authority(&q.join(".finisher"), &e.c, PROJECT, &e.run);
    let l = take(&a, Holder::new(ME).with_activity(&Activity::new()));
    assert_eq!(l.epoch(), 2);
}

/// `leases/` of the folder acquired replaced by a link to another project's `leases/` (held by
/// another server): neither the holder's release nor a let-go writes through it.
#[cfg(unix)]
#[test]
fn a_release_never_writes_through_a_linked_leases_dir() {
    for holder_release in [true, false] {
        let e = env();
        let l = take(&e.a, Holder::new(ME).with_activity(&Activity::new()));
        let (_q, qdot) = project(e.tmp.path(), "Q");
        let b = authority(&qdot, &e.c, PROJECT_Q, RUN_B);
        let busy = Activity::new();
        let _bound = busy.bind();
        let _other = take(&b, Holder::new(OTHER).with_activity(&busy));
        let theirs = fs::read(record_path(&qdot)).unwrap();
        let mine = fs::read(record_path(&e.dot)).unwrap();
        let moved = e.dot.join("leases.mine");
        move_folder(e.dot.join(names::LEASES_DIR), &moved).unwrap();
        std::os::unix::fs::symlink(qdot.join(names::LEASES_DIR), e.dot.join(names::LEASES_DIR))
            .unwrap();
        if holder_release {
            assert!(!l.release(), "released through a link");
        } else {
            drop(l);
            for _ in 0..20 {
                e.c.advance(s(5));
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert_eq!(
            fs::read(record_path(&qdot)).unwrap(),
            theirs,
            "written through the link"
        );
        let kept = fs::read(moved.join(names::branch_record("main"))).unwrap();
        assert_eq!(kept, mine);
    }
}

/// The folder acquired `P` and another project's `Q` (held by another server) swapped back and
/// forth at their paths by a thread while our holder releases, in every window of the release
/// (the looks, the write, the claims after it): `Q`'s record is never written.
#[cfg(unix)]
#[test]
fn a_release_racing_a_folder_swapper_never_writes_another_folder() {
    for _ in 0..50 {
        let e = env();
        let l = take(&e.a, Holder::new(ME).with_activity(&Activity::new()));
        let (q, qdot) = project(e.tmp.path(), "Q");
        let b = authority(&qdot, &e.c, PROJECT_Q, RUN_B);
        let busy = Activity::new();
        let _bound = busy.bind();
        let other = take(&b, Holder::new(OTHER).with_activity(&busy));
        let theirs = fs::read(record_path(&qdot)).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let swapper = {
            let stop = stop.clone();
            let (p, q, t) = (e.p.clone(), q.clone(), e.tmp.path().join("T"));
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    move_folder(&p, &t).unwrap();
                    move_folder(&q, &p).unwrap();
                    move_folder(&t, &q).unwrap();
                }
            })
        };
        std::thread::sleep(Duration::from_micros(50));
        let _ = l.release();
        stop.store(true, Ordering::SeqCst);
        swapper.join().unwrap();
        // Whichever path holds Q's folder now, its record is untouched.
        let at = |dir: &Path| fs::read(record_path(&dir.join(".finisher"))).unwrap();
        assert!(
            at(&e.p) == theirs || at(&q) == theirs,
            "Q's record was written"
        );
        drop(other);
    }
}
