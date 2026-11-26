//! U2 stage 3 Task 5: idle release, the activity signal and the release retry (spec 4 §4.9.3
//! "Idle release", the beat's step 5; §3.5 "Release on a clean close"; §4.9.6 "idle release
//! after its window and never while bound or unexported"). Also the post-write claim re-checks
//! of step 5's releases (a takeover landing just before the release write is not counted ours).
//!
//! Branch leases are taken through the folder authority on a temp folder, with a [`FakeClock`]
//! that moves only when a test advances it; the beat thread polls every 2 ms of real time, so a
//! test waits for what it expects (`eventually`, `Handle::wait_attempts`), never sleeps for it.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use fin_store::lease::activity::Activity;
use fin_store::lease::authority::{
    FolderLeaseAuthority, HeldLease, Holder, LeaseAuthority, LeaseScope,
};
use fin_store::lease::branch::BranchLease;
use fin_store::lease::record::{self, BranchRecord};
use fin_store::lease::scheduler::Handle;
use fin_store::lease::{
    FakeClock, LeaseState, LostKind, Params, fail_branch_record_writes_for_test, names,
};
use fin_store::storage_kind::StorageKind;
use tempfile::TempDir;

const PROJECT: &str = "01jprojectprojectprojectpr";
const ME: &str = "01jserveraserveraserveraaa";
const OTHER: &str = "01jserverbserverbserverbbb";
const RUN_A: &str = "01jrunarunarunarunarunaaaa";
const RUN_B: &str = "01jrunbrunbrunbrunbrunbbbb";

fn s(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

struct Folder {
    _tmp: TempDir,
    dot: PathBuf,
    c: Arc<FakeClock>,
    a: FolderLeaseAuthority,
    beat: Duration,
}

fn folder_on(kind: StorageKind) -> Folder {
    let tmp = tempfile::tempdir().unwrap();
    let dot = tmp.path().join("P").join(".finisher");
    fs::create_dir_all(dot.join(names::LEASES_DIR)).unwrap();
    let c = FakeClock::new();
    let params = Params {
        clock: c.clone(),
        poll: ms(2),
        ..Params::for_kind(kind)
    };
    let beat = params.heartbeat;
    let a = FolderLeaseAuthority::new(&dot, params, None)
        .for_project(PROJECT)
        .with_run(RUN_A);
    Folder {
        _tmp: tmp,
        dot,
        c,
        a,
        beat,
    }
}

fn folder() -> Folder {
    folder_on(StorageKind::Local)
}

impl Folder {
    fn leases(&self) -> PathBuf {
        self.dot.join(names::LEASES_DIR)
    }

    fn record(&self, b: &str) -> BranchRecord {
        let bytes = fs::read(self.leases().join(names::branch_record(b))).unwrap();
        record::decode_branch(&bytes).expect("a valid v4 record")
    }

    fn take(&self, b: &str) -> Box<dyn HeldLease> {
        self.take_as(b, Holder::new(ME, "test"))
    }

    fn take_as(&self, b: &str, who: Holder) -> Box<dyn HeldLease> {
        self.a
            .contender(&LeaseScope::Branch(b.to_string()), &who)
            .try_acquire(&mut || Ok(0))
            .unwrap()
    }

    /// `b` taken with `activity` (handed at its acquisition), and its table's first beat done.
    fn take_with(&self, b: &str, activity: &Activity) -> (Box<dyn HeldLease>, Arc<Handle>) {
        let l = self.take_as(b, Holder::new(ME, "test").with_activity(activity));
        assert_eq!(l.activity().as_ref(), Some(activity));
        let t = table(&*l);
        assert!(t.wait_attempts(1) >= 1);
        (l, t)
    }

    /// Advances the clock one beat and waits for the beat.
    fn beat(&self, t: &Handle) {
        let n = t.beats() + t.failed_beats();
        self.c.advance(self.beat);
        assert!(t.wait_attempts(n + 1) > n, "no beat");
    }

    /// Advances `n` beats, one at a time.
    fn beats(&self, t: &Handle, n: u32) {
        for _ in 0..n {
            self.beat(t);
        }
    }

    /// Another server's takeover of `b` above `e`: its claim, then (`record`) its record.
    fn rival_claims(leases: &std::path::Path, b: &str, e: u64, record: bool) {
        let other = names::own_id(PROJECT, OTHER);
        let claim = leases.join(names::Claims::Branch(b).name(e + 1));
        fs::write(claim, other.as_bytes()).unwrap();
        if record {
            let r = BranchRecord::new(&other, RUN_B, e + 1, &other, 0);
            let path = leases.join(names::branch_record(b));
            fin_store::fsio::write_in_place(&path, &record::encode_branch(&r)).unwrap();
        }
    }
}

fn table(l: &dyn HeldLease) -> Arc<Handle> {
    l.as_any()
        .downcast_ref::<BranchLease>()
        .expect("a branch lease")
        .scheduler()
        .clone()
}

/// Waits (real time, up to 5 s) until `f` holds.
fn eventually(what: &str, f: impl Fn() -> bool) {
    let until = std::time::Instant::now() + s(5);
    while !f() {
        assert!(std::time::Instant::now() < until, "timed out: {what}");
        std::thread::sleep(ms(2));
    }
}

/// Waits until step 5 has run twice more, so it has seen what the clock shows now: a release
/// that is not due must not have happened after this, and activity is seen at this time (the
/// table notes activity when a poll sees it; the fake clock jumps a beat at a time).
fn settle(t: &Handle) {
    t.wait_idle_steps(2);
}

fn held(l: &dyn HeldLease) -> bool {
    matches!(l.state(), LeaseState::Held { .. })
}

// --- the window ------------------------------------------------------------------------------

/// The window on `kind`: still held one beat short of it, released (§3.5's release write) once
/// it has passed with no activity.
fn released_after(kind: StorageKind, beats: u32) {
    let f = folder_on(kind);
    let a = Activity::new();
    let (l, t) = f.take_with("main", &a);
    f.beats(&t, beats - 1);
    settle(&t);
    assert!(held(&*l), "released early: {:?}", l.state());
    assert!(!f.record("main").released);
    f.beat(&t);
    eventually("the idle release", || f.record("main").released);
    eventually("the lease learns it", || !held(&*l));
    assert_eq!(l.state().lost_kind(), Some(LostKind::IdleReleased));
    let refused = l.check().unwrap_err();
    assert_eq!(
        refused.kind,
        LostKind::IdleReleased,
        "a released lease fences nothing"
    );
    assert_eq!(t.idle_released(), 1);
    assert_eq!(t.held(), 0, "its entry left the table");
}

#[test]
fn an_idle_lease_is_released_after_six_beats() {
    released_after(StorageKind::Local, 6);
}

#[test]
fn on_a_sync_folder_the_window_is_ten_beats() {
    let kind = StorageKind::Sync(fin_store::conflict_names::Provider::Dropbox);
    assert_eq!(Params::for_kind(kind).idle_after, s(600));
    assert_eq!(Params::for_kind(StorageKind::Local).idle_after, s(30));
    assert_eq!(Params::for_kind(StorageKind::Network).idle_after, s(30));
    released_after(kind, 10);
}

/// `kind` of activity at 4 beats into the window keeps the lease past the window's end, and
/// the window then runs again from where the activity ended.
fn activity_restarts_the_window(start: impl FnOnce(&Activity) -> Box<dyn FnOnce()>) {
    let f = folder();
    let a = Activity::new();
    let (l, t) = f.take_with("main", &a);
    f.beats(&t, 4);
    let end = start(&a);
    settle(&t);
    // Kept while it lasts, well past the window.
    f.beats(&t, 10);
    settle(&t);
    assert!(held(&*l), "released while active: {:?}", l.state());
    end();
    settle(&t);
    f.beats(&t, 5);
    settle(&t);
    assert!(held(&*l), "the window did not start again");
    assert!(!f.record("main").released);
    f.beat(&t);
    eventually("released once idle again", || f.record("main").released);
    eventually("the lease learns it", || !held(&*l));
}

#[test]
fn a_commit_restarts_the_window() {
    let f = folder();
    let a = Activity::new();
    let (l, t) = f.take_with("main", &a);
    f.beats(&t, 4);
    settle(&t);
    a.committed();
    settle(&t);
    f.beats(&t, 5);
    settle(&t);
    assert!(
        held(&*l),
        "released 6 beats after acquisition despite the commit"
    );
    f.beat(&t);
    eventually("released 6 beats after the commit", || {
        f.record("main").released
    });
}

#[test]
fn a_write_in_flight_keeps_the_lease() {
    activity_restarts_the_window(|a| {
        let w = a.writing();
        Box::new(move || drop(w))
    });
}

#[test]
fn unexported_rows_keep_the_lease() {
    activity_restarts_the_window(|a| {
        a.set_unexported(true);
        let a = a.clone();
        Box::new(move || a.set_unexported(false))
    });
}

#[test]
fn a_binding_keeps_the_lease_while_it_lives() {
    activity_restarts_the_window(|a| {
        let b1 = a.bind();
        let b2 = a.bind();
        let a = a.clone();
        Box::new(move || {
            drop(b1);
            assert_eq!(a.bindings(), 1);
            drop(b2);
        })
    });
}

/// D2: the gate itself is Task 7's; here the flag the store will set.
#[test]
fn a_lease_with_a_pending_gate_is_not_idle_released() {
    activity_restarts_the_window(|a| {
        a.set_gate_pending(true);
        let a = a.clone();
        Box::new(move || a.set_gate_pending(false))
    });
}

/// An activity busy before the acquisition keeps the lease from its first poll: it is handed
/// over with the acquisition, not after it.
#[test]
fn an_activity_handed_at_acquisition_counts_from_the_start() {
    let f = folder();
    let a = Activity::new();
    let bound = a.bind();
    let (l, t) = f.take_with("main", &a);
    f.beats(&t, 10);
    settle(&t);
    assert!(held(&*l), "released while bound: {:?}", l.state());
    drop(bound);
    settle(&t);
    f.beats(&t, 6);
    eventually("released once idle", || f.record("main").released);
}

/// A lease never handed an activity is idle from its acquisition; one handed a new activity
/// starts the window again.
#[test]
fn a_new_activity_starts_the_window_again() {
    let f = folder();
    let l = f.take("main");
    let t = table(&*l);
    assert!(t.wait_attempts(1) >= 1);
    f.beats(&t, 4);
    l.set_activity(&Activity::new());
    settle(&t);
    f.beats(&t, 5);
    settle(&t);
    assert!(held(&*l));
    f.beat(&t);
    eventually("released", || f.record("main").released);
}

// --- a write between its fence and its commit ------------------------------------------------

/// `HeldLease::fence_write` marks the write in flight before its fence and keeps it marked
/// while the fence is held (through the commit): an idle release falling due then waits, and the
/// window starts again once the write ends.
#[test]
fn a_write_between_its_fence_and_its_commit_keeps_the_lease() {
    let f = folder();
    let a = Activity::new();
    let (l, t) = f.take_with("main", &a);
    // A bound branch keeps the table beating whatever becomes of main.
    let other = Activity::new();
    let _bound = other.bind();
    let _keep = f.take_as("br1", Holder::new(ME, "test").with_activity(&other));
    f.beats(&t, 5);
    settle(&t);
    let w = l.fence_write(Some(s(1))).expect("the fence passes");
    assert_eq!(w.epoch(), l.epoch());
    // The window would have ended here, and long after.
    f.beats(&t, 8);
    settle(&t);
    assert!(held(&*l), "released under a write: {:?}", l.state());
    assert!(!f.record("main").released);
    drop(w);
    settle(&t);
    f.beats(&t, 5);
    settle(&t);
    assert!(held(&*l), "the window did not start again at the commit");
    f.beat(&t);
    eventually("released once idle", || f.record("main").released);
}

/// A refused `fence_write` leaves nothing marked in flight.
#[test]
fn a_refused_write_fence_marks_nothing() {
    let f = folder();
    let a = Activity::new();
    let (l, t) = f.take_with("main", &a);
    let _keep = f.take("br1");
    Folder::rival_claims(&f.leases(), "main", l.epoch(), true);
    let refused = l.fence_write(None).unwrap_err();
    assert_eq!(refused.kind, LostKind::Evidence);
    let busy = format!("{a:?}");
    assert!(busy.contains("busy: false"), "{busy}");
    drop(t);
}

// --- a bound lease is still lost -------------------------------------------------------------

#[test]
fn a_bound_lease_is_still_lost_by_evidence() {
    let f = folder();
    let a = Activity::new();
    let (l, t) = f.take_with("main", &a);
    // Another branch keeps the table beating once main is lost.
    let _keep = f.take_as("br1", Holder::new(ME, "test").with_activity(&a));
    let _bound = a.bind();
    Folder::rival_claims(&f.leases(), "main", l.epoch(), true);
    let rival = f.record("main");
    f.beat(&t);
    let lost = l.quick_check().unwrap_err();
    assert!(!lost.transient, "{lost:?}");
    assert_eq!(lost.kind, LostKind::Evidence);
    f.beats(&t, 8);
    settle(&t);
    assert_eq!(f.record("main"), rival, "nothing of ours written over it");
    assert_eq!(t.idle_released(), 0);
}

#[test]
fn a_bound_lease_is_still_lost_by_the_self_fence() {
    let f = folder();
    let a = Activity::new();
    let (l, t) = f.take_with("main", &a);
    let _bound = a.bind();
    t.fail_beats(u32::MAX);
    // 2×TTL = 20 s with no beat passing.
    for _ in 0..5 {
        let n = t.beats() + t.failed_beats();
        f.c.advance(f.beat);
        t.wait_attempts(n + 1);
    }
    eventually("self-fenced", || t.lost().is_some());
    let lost = l.quick_check().unwrap_err();
    assert!(!lost.transient);
    assert_eq!(lost.kind, LostKind::SelfFenced);
    assert!(!f.record("main").released, "a fenced table writes nothing");
}

// --- the release retry -----------------------------------------------------------------------

/// An idle release whose write fails is retried at the next beat; until it lands the lease reads
/// as held (its state, its fence, and its record for other servers).
#[test]
fn a_failed_idle_release_is_retried_at_the_next_beat() {
    let f = folder();
    let a = Activity::new();
    let (l, t) = f.take_with("main", &a);
    fail_branch_record_writes_for_test(&f.leases(), "main", 1);
    f.beats(&t, 6);
    eventually("the first release attempt", || t.failed_releases() == 1);
    settle(&t);
    assert!(held(&*l), "{:?}", l.state());
    assert_eq!(l.check().unwrap(), l.epoch(), "its fence still passes");
    assert!(!f.record("main").released, "the record still reads held");
    assert_eq!(t.held(), 1);
    f.beat(&t);
    eventually("the retry lands", || f.record("main").released);
    eventually("the lease learns it", || !held(&*l));
    assert_eq!((t.idle_released(), t.failed_releases()), (1, 1));
}

/// An idle release whose write lands but cannot be read back (an EIO, an empty SMB placeholder)
/// counts as failed and leaves the lease held, but the record may read released to other servers
/// already: the fence pass step 5 ran before the write must not be trusted after it. A store's
/// fence within the next second runs a pass of its own, which finds the record released.
#[test]
fn a_landed_idle_release_leaves_no_fence_pass_to_trust() {
    let f = folder();
    let a = Activity::new();
    let (l, t) = f.take_with("main", &a);
    let leases = f.leases();
    t.before_next_release_write(move || {
        fin_store::lease::fault_branch_record_reads_for_test(
            &leases,
            "main",
            0,
            fin_store::lease::ReadFault::Error(std::io::ErrorKind::Other),
            1,
        );
    });
    f.beats(&t, 6);
    eventually("the first release attempt", || t.failed_releases() == 1);
    assert!(f.record("main").released, "the release write landed");
    assert!(held(&*l), "{:?}", l.state());
    let w = a.writing();
    let r = l.check_recent(s(1));
    drop(w);
    assert!(r.is_err(), "fence passed over a released record: {r:?}");
}

/// The holder's release the same way: the lease is let go before its write, so no fence of it
/// passes afterwards, whatever a pass before the write found.
#[test]
fn no_fence_passes_after_a_failed_holder_release() {
    let f = folder();
    let a = Activity::new();
    let (l, t) = f.take_with("main", &a);
    let _keep = f.take("br1");
    let fence = l.fence();
    fail_branch_record_writes_for_test(&f.leases(), "main", 1);
    assert!(!l.release(), "the write failed");
    assert_eq!(fence.check().unwrap_err().kind, LostKind::LetGo);
    assert_eq!(fence.quick_check().unwrap_err().kind, LostKind::LetGo);
    // A fence of the lease left keeps its release waiting (no write past a fence, #429).
    drop(fence);
    f.beat(&t);
    eventually("the retry lands", || f.record("main").released);
}

/// `HeldLease::release` whose write fails: the authority keeps the release and retries it (the
/// caller releases once and never re-sends); the record reads held until it lands, and the beat
/// keeps it alive meanwhile.
#[test]
fn a_failed_release_is_retried_by_the_authority() {
    let f = folder();
    let a = Activity::new();
    let (l, t) = f.take_with("main", &a);
    let _keep = f.take("br1");
    fail_branch_record_writes_for_test(&f.leases(), "main", 1);
    assert!(!l.release(), "the write failed");
    assert!(!f.record("main").released, "put back held");
    assert_eq!(t.held(), 2, "kept in the table, beaten for");
    f.beat(&t);
    eventually("the retry lands", || f.record("main").released);
    eventually("its entry goes", || t.held() == 1);
    assert_eq!(t.released(), 1);
    assert!(t.lost().is_none());
}

// --- re-taking our own released record -------------------------------------------------------

/// §4.9.3 "The ordering rule": re-taking one's own released record needs no directory-cache
/// wait. The acquisition reports nothing another server could have written since our epoch.
#[test]
fn re_taking_our_own_released_record_needs_no_directory_cache_wait() {
    let f = folder();
    let me = names::own_id(PROJECT, ME);
    let a = Activity::new();
    let (l, t) = f.take_with("main", &a);
    let first = l.epoch();
    // Released idle (the beat's write), then re-taken.
    f.beats(&t, 6);
    eventually("idle release", || f.record("main").released);
    // Its release done (the claims re-checked after the write): no longer live here.
    eventually("the lease learns it", || !held(&*l));
    let again = f.take("main");
    assert!(again.epoch() > first);
    assert_eq!(again.previous().record.as_deref(), Some(me.as_str()));
    assert!(
        !again.previous().other_writer_since(&me, first),
        "{:?}",
        again.previous()
    );
    // Released by its holder (a clean close), then re-taken.
    let second = again.epoch();
    assert!(again.release());
    let third = f.take("main");
    assert!(
        !third.previous().other_writer_since(&me, second),
        "{:?}",
        third.previous()
    );
}

// --- a takeover just before a release's write (the post-write re-checks) ---------------------

/// Step 5's release of a let-go lease: another server's claim and record land between the
/// release's looks and its write. The release overwrites that record, so it must not count as
/// ours: the claims listed again after the write show the takeover (`NotOurs`, not `Written`).
#[test]
fn a_takeover_just_before_a_let_go_release_write_is_not_ours() {
    let f = folder();
    let a = Activity::new();
    let (l, t) = f.take_with("main", &a);
    let _keep = f.take("br1");
    let e = l.epoch();
    let leases = f.leases();
    t.before_next_release_write(move || Folder::rival_claims(&leases, "main", e, true));
    drop(l);
    eventually("step 5 drops main", || t.held() == 1);
    assert_eq!((t.released(), t.let_go_not_ours()), (0, 1));
}

/// The same for the mend of our own torn release (§3.5's #55 exception): a takeover's claim
/// landing right before the mend writes it released.
#[test]
fn a_takeover_during_the_mend_of_a_torn_release_is_not_ours() {
    let f = folder();
    let a = Activity::new();
    let (l, t) = f.take_with("main", &a);
    let _keep = f.take("br1");
    let e = l.epoch();
    let mine = f.record("main");
    let released = BranchRecord {
        released: true,
        ..mine.clone()
    };
    let (old, new) = (
        record::encode_branch(&mine),
        record::encode_branch(&released),
    );
    let cut = old.iter().zip(&new).position(|(o, n)| o != n).unwrap() + 1;
    let mut torn = old.to_vec();
    torn[..cut].copy_from_slice(&new[..cut]);
    let path = f.leases().join(names::branch_record("main"));
    let fence = l.fence();
    drop(l);
    fin_store::fsio::write_in_place(&path, &torn).unwrap();
    let leases = f.leases();
    t.before_next_release_write(move || Folder::rival_claims(&leases, "main", e, false));
    drop(fence);
    eventually("step 5 drops main", || t.held() == 1);
    // Later polls must not count our own (overwriting) release as written either.
    f.c.advance(s(2));
    settle(&t);
    assert_eq!((t.released(), t.let_go_not_ours()), (0, 1));
}

/// An idle release overtaken the same way: the lease is lost (another server's), not counted
/// released.
#[test]
fn a_takeover_just_before_an_idle_release_write_is_not_ours() {
    let f = folder();
    let a = Activity::new();
    let (l, t) = f.take_with("main", &a);
    let e = l.epoch();
    let leases = f.leases();
    t.before_next_release_write(move || Folder::rival_claims(&leases, "main", e, true));
    f.beats(&t, 6);
    eventually("the lease learns it", || !held(&*l));
    assert_eq!((t.idle_released(), t.let_go_not_ours()), (0, 1));
    assert_eq!(l.check().unwrap_err().kind, LostKind::Evidence);
}
