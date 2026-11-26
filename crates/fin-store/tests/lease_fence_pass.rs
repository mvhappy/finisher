//! U2 stage 3 Task 4: the shared fence pass (spec 4 §4.9.3 "The holder" step 2, "Fencing rides
//! on the shared beat"; §3.5 "Heartbeat and fencing": evidence, not evidence, the 1 s window and
//! the 10 re-reads 20 ms apart; §4.9.6 "one listing per fence pass whatever N").
//!
//! The trait-level tests run twice: on the folder authority (leases taken through it on a temp
//! folder, a [`FakeClock`] that moves only when a test advances it, I/O counted by test hooks at
//! the listing and the record read) and on the in-memory double (`seam_support::mem_lease`),
//! through the same traits. The beat's own pass (step 2) is the folder's: the double has no
//! beat. Tests wait for a beat attempt through `Handle::wait_attempts`, never by sleeping.

mod seam_support;

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use fin_store::lease::authority::{
    FenceVerdict, FolderLeaseAuthority, HeldLease, Holder, LeaseAuthority, LeaseScope,
};
use fin_store::lease::branch::BranchLease;
use fin_store::lease::record::{self, BranchRecord};
use fin_store::lease::scheduler::Handle;
use fin_store::lease::{
    FakeClock, MonoClock, Params, ReadFault, branch_record_reads_for_test, claim,
    fault_branch_record_reads_for_test, names,
};
use fin_store::storage_kind::StorageKind;
use seam_support::mem_lease::MemLeaseAuthority;
use tempfile::TempDir;

const PROJECT: &str = "01jprojectprojectprojectpr";
const ME: &str = "01jserveraserveraserveraaa";
const OTHER: &str = "01jserverbserverbserverbbb";
const RUN_A: &str = "01jrunarunarunarunarunaaaa";
const RUN_B: &str = "01jrunbrunbrunbrunbrunbbbb";
/// §3.5's window: a fence trusts a pass that passed this recently.
const WINDOW: Duration = Duration::from_secs(1);

fn s(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn branch(i: usize) -> String {
    if i == 0 {
        "main".to_string()
    } else {
        format!("br{i}")
    }
}

fn scope(b: &str) -> LeaseScope {
    LeaseScope::Branch(b.to_string())
}

/// What a test needs of an authority, folder or double.
trait Fixture {
    fn auth(&self) -> &dyn LeaseAuthority;
    fn take(&self, b: &str) -> Box<dyn HeldLease>;
    /// Another server takes `b` over (evidence: a record naming it, at a higher epoch).
    fn rival_takes(&self, b: &str);
    /// The next listing of the leases fails (not transient).
    fn fail_next_listing(&self);
    /// The next read of `b`'s record fails (not transient).
    fn fail_next_read(&self, b: &str);
    /// Listings and record reads so far.
    fn io(&self) -> (u64, u64);
    fn advance(&self, by: Duration);
    /// Waits until nothing runs on its own (the folder's first beat).
    fn settle(&self, _held: &[Box<dyn HeldLease>]) {}
}

// --- the folder authority ------------------------------------------------------------------

struct Folder {
    _tmp: TempDir,
    dot: PathBuf,
    c: Arc<FakeClock>,
    a: FolderLeaseAuthority,
}

fn folder() -> Folder {
    let tmp = tempfile::tempdir().unwrap();
    let dot = tmp.path().join("P").join(".finisher");
    fs::create_dir_all(dot.join(names::LEASES_DIR)).unwrap();
    let c = FakeClock::new();
    let params = Params {
        clock: c.clone(),
        poll: ms(2),
        ..Params::for_kind(StorageKind::Local)
    };
    let a = FolderLeaseAuthority::new(&dot, params, None)
        .for_project(PROJECT)
        .with_run(RUN_A);
    Folder {
        _tmp: tmp,
        dot,
        c,
        a,
    }
}

impl Folder {
    fn leases(&self) -> PathBuf {
        self.dot.join(names::LEASES_DIR)
    }

    fn record(&self, b: &str) -> BranchRecord {
        let bytes = fs::read(self.leases().join(names::branch_record(b))).unwrap();
        record::decode_branch(&bytes).expect("a valid v4 record")
    }
}

fn table(l: &dyn HeldLease) -> Arc<Handle> {
    l.as_any()
        .downcast_ref::<BranchLease>()
        .expect("a branch lease")
        .scheduler()
        .clone()
}

/// Advances `c` by `by` and waits for the table's next beat attempt.
fn beat_after(c: &FakeClock, t: &Handle, by: Duration) {
    let n = t.beats() + t.failed_beats();
    c.advance(by);
    assert!(t.wait_attempts(n + 1) > n, "no beat after {by:?}");
}

impl Fixture for Folder {
    fn auth(&self) -> &dyn LeaseAuthority {
        &self.a
    }

    fn take(&self, b: &str) -> Box<dyn HeldLease> {
        self.a
            .contender(&scope(b), &Holder::new(ME, "test"))
            .try_acquire(&mut || Ok(0))
            .unwrap()
    }

    fn rival_takes(&self, b: &str) {
        let e = self.record(b).epoch + 1;
        let other = names::own_id(PROJECT, OTHER);
        let claim = self.leases().join(names::Claims::Branch(b).name(e));
        fs::write(claim, other.as_bytes()).unwrap();
        let r = BranchRecord::new(&other, RUN_B, e, &other, 0);
        let path = self.leases().join(names::branch_record(b));
        fin_store::fsio::write_in_place_or_create(&path, &record::encode_branch(&r)).unwrap();
    }

    fn fail_next_listing(&self) {
        claim::fail_next_list_for_test(&self.leases(), ErrorKind::PermissionDenied);
    }

    fn fail_next_read(&self, b: &str) {
        let fault = ReadFault::Error(ErrorKind::PermissionDenied);
        fault_branch_record_reads_for_test(&self.leases(), b, 0, fault, 1);
    }

    fn io(&self) -> (u64, u64) {
        let leases = self.leases();
        (
            claim::listings_for_test(&leases),
            branch_record_reads_for_test(&leases),
        )
    }

    fn advance(&self, by: Duration) {
        self.c.advance(by);
    }

    fn settle(&self, held: &[Box<dyn HeldLease>]) {
        assert!(table(&*held[0]).wait_attempts(1) >= 1);
    }
}

// --- the in-memory double ------------------------------------------------------------------

struct Mem {
    c: Arc<FakeClock>,
    a: MemLeaseAuthority,
}

fn mem() -> Mem {
    let c = FakeClock::new();
    let a = MemLeaseAuthority::new(c.clone() as Arc<dyn MonoClock>);
    Mem { c, a }
}

impl Fixture for Mem {
    fn auth(&self) -> &dyn LeaseAuthority {
        &self.a
    }

    fn take(&self, b: &str) -> Box<dyn HeldLease> {
        self.a
            .contender(&scope(b), &Holder::new(ME, "test"))
            .try_acquire(&mut || Ok(0))
            .unwrap()
    }

    fn rival_takes(&self, b: &str) {
        let _gone = self
            .a
            .contender(&scope(b), &Holder::new(OTHER, "rival"))
            .takeover(true, &mut || Ok(0))
            .unwrap();
    }

    fn fail_next_listing(&self) {
        self.a.fail_next_listing();
    }

    fn fail_next_read(&self, b: &str) {
        self.a.fail_next_read(&scope(b));
    }

    fn io(&self) -> (u64, u64) {
        (self.a.listings(), self.a.reads())
    }

    fn advance(&self, by: Duration) {
        self.c.advance(by);
    }
}

// --- the trait-level tests, on both ----------------------------------------------------------

fn take_n(f: &dyn Fixture, n: usize) -> Vec<Box<dyn HeldLease>> {
    let held: Vec<_> = (0..n).map(|i| f.take(&branch(i))).collect();
    f.settle(&held);
    held
}

fn keys(held: &[Box<dyn HeldLease>]) -> Vec<(LeaseScope, u64)> {
    held.iter()
        .enumerate()
        .map(|(i, l)| (scope(&branch(i)), l.epoch()))
        .collect()
}

fn verdict(pass: &fin_store::lease::authority::FencePass, b: &str, e: u64) -> FenceVerdict {
    pass.verdict(&scope(b), e)
        .cloned()
        .unwrap_or_else(|| panic!("the pass does not cover {b} at {e}: {pass:?}"))
}

/// §4.9.6: one uncached listing of the leases and one read of each held record per pass,
/// whatever the number of leases.
fn one_listing_and_n_reads_per_pass(f: &dyn Fixture, n: usize) {
    let held = take_n(f, n);
    let (l0, r0) = f.io();
    let pass = f.auth().fence_pass(&keys(&held));
    let (l1, r1) = f.io();
    assert_eq!(l1 - l0, 1, "N = {n}: listings");
    assert_eq!(r1 - r0, n as u64, "N = {n}: record reads");
    assert!(pass.check_error.is_none(), "{pass:?}");
    assert!(
        pass.server_ms.is_some(),
        "the listing's server time: {pass:?}"
    );
    for (i, l) in held.iter().enumerate() {
        assert_eq!(verdict(&pass, &branch(i), l.epoch()), FenceVerdict::Held);
    }
}

/// Evidence against one branch loses that branch alone; the others stay held at their epochs.
fn evidence_loses_only_that_branch(f: &dyn Fixture) {
    let held = take_n(f, 3);
    let epochs: Vec<u64> = held.iter().map(|l| l.epoch()).collect();
    f.rival_takes("br1");
    let pass = f.auth().fence_pass(&keys(&held));
    assert_eq!(verdict(&pass, "main", epochs[0]), FenceVerdict::Held);
    assert!(
        matches!(verdict(&pass, "br1", epochs[1]), FenceVerdict::Lost(_)),
        "{pass:?}"
    );
    assert_eq!(verdict(&pass, "br2", epochs[2]), FenceVerdict::Held);
    // The loss is known in memory at once, and is no transient refusal.
    let lost = held[1].quick_check().unwrap_err();
    assert!(!lost.transient, "{lost:?}");
    assert!(!held[1].check().unwrap_err().transient);
    assert_eq!(held[0].check().unwrap(), epochs[0]);
    assert_eq!(held[2].check().unwrap(), epochs[2]);
    assert_eq!(held[0].quick_check().unwrap(), epochs[0]);
}

/// A listing error is no evidence: every branch's verdict is a failed pass (`LEASE_CHECK`), and
/// every lease stays held.
fn a_listing_error_fails_the_pass_for_every_branch(f: &dyn Fixture) {
    let held = take_n(f, 2);
    f.fail_next_listing();
    let pass = f.auth().fence_pass(&keys(&held));
    let why = pass.check_error.clone().expect("a check error");
    assert!(why.contains("LEASE_CHECK"), "{why}");
    for (i, l) in held.iter().enumerate() {
        assert!(
            matches!(
                verdict(&pass, &branch(i), l.epoch()),
                FenceVerdict::Unsure(_)
            ),
            "{pass:?}"
        );
        assert!(l.quick_check().is_ok());
    }
    // The next pass lists again and passes.
    for l in &held {
        assert_eq!(l.check().unwrap(), l.epoch());
    }
}

/// A failed read of one record is no evidence: that branch's pass failed, the others passed.
fn a_failed_read_fails_the_pass_for_that_branch_only(f: &dyn Fixture) {
    let held = take_n(f, 2);
    f.fail_next_read("br1");
    let pass = f.auth().fence_pass(&keys(&held));
    assert!(pass.check_error.is_none());
    assert_eq!(verdict(&pass, "main", held[0].epoch()), FenceVerdict::Held);
    assert!(matches!(
        verdict(&pass, "br1", held[1].epoch()),
        FenceVerdict::Unsure(_)
    ));
    assert!(held[1].quick_check().is_ok(), "not lost");
    assert_eq!(held[1].check().unwrap(), held[1].epoch());
}

/// §3.5's window: a fence trusts a pass that covered its branch within 1 s; past that, one pass
/// runs for every lease that asks, not one per branch.
fn a_fence_trusts_a_covering_pass_within_one_second(f: &dyn Fixture) {
    let held = take_n(f, 3);
    let _ = f.auth().fence_pass(&keys(&held));
    let io = f.io();
    for l in &held {
        assert_eq!(l.check_recent(WINDOW).unwrap(), l.epoch());
    }
    f.advance(WINDOW);
    for l in &held {
        assert_eq!(l.check_recent(WINDOW).unwrap(), l.epoch());
    }
    assert_eq!(f.io(), io, "trusted: no I/O within the window");
    f.advance(ms(1));
    for l in &held {
        assert_eq!(l.check_recent(WINDOW).unwrap(), l.epoch());
    }
    let after = f.io();
    assert_eq!(after.0 - io.0, 1, "one pass for three fences");
    assert_eq!(after.1 - io.1, 3, "one read per held record");
}

/// A pass that did not cover a branch is not trusted for it.
fn a_pass_trusted_only_for_the_branches_it_covered(f: &dyn Fixture) {
    let held = take_n(f, 2);
    f.advance(s(2));
    let _ = f.auth().fence_pass(&[(scope("main"), held[0].epoch())]);
    let io = f.io();
    assert_eq!(held[0].check_recent(WINDOW).unwrap(), held[0].epoch());
    assert_eq!(f.io(), io);
    assert_eq!(held[1].check_recent(WINDOW).unwrap(), held[1].epoch());
    assert_eq!(f.io().0 - io.0, 1, "br1 was not covered: a pass ran");
}

/// A failed pass is not trusted: the next fence runs a pass of its own.
fn a_failed_pass_leaves_nothing_to_trust(f: &dyn Fixture) {
    let held = take_n(f, 1);
    let _ = f.auth().fence_pass(&keys(&held));
    f.fail_next_listing();
    let _ = f.auth().fence_pass(&keys(&held));
    let io = f.io();
    assert_eq!(held[0].check_recent(WINDOW).unwrap(), held[0].epoch());
    assert_eq!(f.io().0 - io.0, 1);
}

macro_rules! on_both {
    ($($name:ident => $body:expr;)*) => {
        mod folder_authority {
            use super::*;
            $(#[test] fn $name() { let f = folder(); ($body)(&f as &dyn Fixture); })*
        }
        mod memory_double {
            use super::*;
            $(#[test] fn $name() { let f = mem(); ($body)(&f as &dyn Fixture); })*
        }
    };
}

on_both! {
    one_listing_per_pass_for_1_lease => |f| one_listing_and_n_reads_per_pass(f, 1);
    one_listing_per_pass_for_5_leases => |f| one_listing_and_n_reads_per_pass(f, 5);
    one_listing_per_pass_for_20_leases => |f| one_listing_and_n_reads_per_pass(f, 20);
    evidence_against_one_branch_loses_it_alone => evidence_loses_only_that_branch;
    a_listing_error_is_no_evidence => a_listing_error_fails_the_pass_for_every_branch;
    a_failed_read_is_no_evidence => a_failed_read_fails_the_pass_for_that_branch_only;
    fences_trust_a_pass_within_one_second => a_fence_trusts_a_covering_pass_within_one_second;
    trust_needs_a_pass_that_covered_the_branch => a_pass_trusted_only_for_the_branches_it_covered;
    a_failed_pass_is_not_trusted => a_failed_pass_leaves_nothing_to_trust;
}

// --- the folder's own: torn reads and the beat's pass -----------------------------------------

/// §3.5: a torn read is re-read 10 times 20 ms apart; still torn, the pass failed for that
/// branch (no evidence); settled within them, it passes.
#[test]
fn a_torn_record_is_re_read_ten_times_before_the_pass_fails_for_it() {
    let f = folder();
    let held = take_n(&f, 2);
    let k = keys(&held);
    fault_branch_record_reads_for_test(&f.leases(), "br1", 0, ReadFault::Torn, 11);
    let (_, r0) = f.io();
    let pass = f.a.fence_pass(&k);
    assert_eq!(f.io().1 - r0, 1 + 11, "main once, br1 once and 10 re-reads");
    assert_eq!(verdict(&pass, "main", k[0].1), FenceVerdict::Held);
    assert!(
        matches!(verdict(&pass, "br1", k[1].1), FenceVerdict::Unsure(_)),
        "{pass:?}"
    );
    assert!(held[1].quick_check().is_ok());
    fault_branch_record_reads_for_test(&f.leases(), "br1", 0, ReadFault::Torn, 10);
    let pass = f.a.fence_pass(&k);
    assert_eq!(
        verdict(&pass, "br1", k[1].1),
        FenceVerdict::Held,
        "settled on the last re-read"
    );
}

/// Step 2 of the beat is the shared pass: evidence against one branch loses it alone, and the
/// beat still passes for the others.
#[test]
fn the_beat_loses_a_branch_on_evidence_and_keeps_the_others() {
    let f = folder();
    let held = take_n(&f, 3);
    let t = table(&*held[0]);
    let beats = t.beats();
    f.rival_takes("br1");
    beat_after(&f.c, &t, s(5));
    assert_eq!(t.beats(), beats + 1, "the beat passed");
    assert!(t.lost().is_none());
    assert!(
        held[1].quick_check().is_err(),
        "br1 lost by the beat's pass"
    );
    assert!(held[0].quick_check().is_ok() && held[2].quick_check().is_ok());
    assert_eq!(t.held(), 2);
}

/// A listing error in the beat's pass is no evidence, only a failed beat (retried after 1 s).
#[test]
fn a_listing_error_in_the_beat_is_a_failed_beat() {
    let f = folder();
    let held = take_n(&f, 2);
    let t = table(&*held[0]);
    let failed = t.failed_beats();
    f.fail_next_listing();
    beat_after(&f.c, &t, s(5));
    assert_eq!(t.failed_beats(), failed + 1);
    assert!(held.iter().all(|l| l.quick_check().is_ok()));
    beat_after(&f.c, &t, s(1));
    assert_eq!(t.failed_beats(), failed + 1, "the retry passed");
}

/// A torn record of one branch fails the beat's pass for it: no evidence, but no beat either
/// (§3.5: the deadline runs from the last beat that passed every step).
#[test]
fn an_unsure_branch_in_the_beat_is_a_failed_beat() {
    let f = folder();
    let held = take_n(&f, 2);
    let t = table(&*held[0]);
    let failed = t.failed_beats();
    let fault = ReadFault::Error(ErrorKind::PermissionDenied);
    fault_branch_record_reads_for_test(&f.leases(), "br1", 0, fault, 1);
    beat_after(&f.c, &t, s(5));
    assert_eq!(t.failed_beats(), failed + 1);
    assert!(held.iter().all(|l| l.quick_check().is_ok()));
}

/// The beat's pass is stored: a fence within 1 s of it trusts it; a failed beat leaves nothing
/// to trust (§3.5: the next commit runs a full check).
#[test]
fn fences_trust_the_beats_pass_and_not_a_failed_beat() {
    let f = folder();
    let held = take_n(&f, 2);
    let t = table(&*held[0]);
    beat_after(&f.c, &t, s(5));
    let io = f.io();
    assert!(held.iter().all(|l| l.check_recent(WINDOW).is_ok()));
    assert_eq!(f.io(), io, "the beat's pass is trusted");
    t.fail_beats(1);
    beat_after(&f.c, &t, s(5));
    let io = f.io();
    assert!(held[0].check_recent(s(10)).is_ok());
    assert_eq!(f.io().0 - io.0, 1, "a failed beat leaves no pass to trust");
}

/// A lease let go (dropped while held) and then lost by evidence is not released by step 5: the
/// record is another server's.
#[test]
fn a_let_go_lease_lost_by_evidence_is_never_released_over_the_new_holder() {
    let f = folder();
    let mut held = take_n(&f, 2);
    let t = table(&*held[0]);
    let br1 = held.pop().unwrap();
    let fence = br1.fence();
    drop(br1);
    f.rival_takes("br1");
    let rival = f.record("br1");
    beat_after(&f.c, &t, s(5));
    assert_eq!(t.held(), 1, "br1 left the table on evidence");
    drop(fence);
    beat_after(&f.c, &t, s(5));
    beat_after(&f.c, &t, s(5));
    assert_eq!(f.record("br1"), rival);
    assert_eq!(t.released(), 0, "nothing of ours was released");
}
