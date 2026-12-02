//! U2 stage 3 Task 4: the shared fence pass (spec 4 §4.9.3 "The holder" step 2, "Fencing rides
//! on the shared beat"; §3.5 "Heartbeat and fencing": evidence, not evidence, the 1 s window and
//! the 10 re-reads 20 ms apart; §4.9.6 "one listing per fence pass whatever N").
//!
//! The trait-level tests run twice: on the folder authority (leases taken through it on a temp
//! folder, a [`FakeClock`] that moves only when a test advances it, I/O counted by test hooks at
//! the listing and the record read) and on the in-memory double (`seam_support::mem_lease`),
//! through the same traits. The beat's own pass (step 2) is the folder's: the double has no
//! beat. Tests wait for a beat attempt through `Handle::wait_attempts`, never by sleeping.

use crate::seam_support;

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
    /// Every read of `b`'s record fails from now on (`false`: none does).
    fn fail_reads(&self, b: &str, failing: bool);
    /// Advances the clock by `by`, and then one pass runs over `held` (the folder's beat).
    fn beat(&self, held: &[Box<dyn HeldLease>], by: Duration);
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
        // Not about idle release (`lease_idle`): its leases never idle out here.
        idle_after: Duration::from_secs(1 << 40),
        ..Params::for_kind(StorageKind::Local)
    };
    let a = FolderLeaseAuthority::new(&dot, params)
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
            .contender(&scope(b), &Holder::new(ME))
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

    fn fail_reads(&self, b: &str, failing: bool) {
        let fault = ReadFault::Error(ErrorKind::PermissionDenied);
        let n = if failing { 100_000 } else { 0 };
        fault_branch_record_reads_for_test(&self.leases(), b, 0, fault, n);
    }

    fn beat(&self, held: &[Box<dyn HeldLease>], by: Duration) {
        beat_after(&self.c, &table(&*held[0]), by);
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
            .contender(&scope(b), &Holder::new(ME))
            .try_acquire(&mut || Ok(0))
            .unwrap()
    }

    fn rival_takes(&self, b: &str) {
        let _gone = self
            .a
            .contender(&scope(b), &Holder::new(OTHER))
            .takeover(true, &mut || Ok(0))
            .unwrap();
    }

    fn fail_next_listing(&self) {
        self.a.fail_next_listing();
    }

    fn fail_next_read(&self, b: &str) {
        self.a.fail_next_read(&scope(b));
    }

    fn fail_reads(&self, b: &str, failing: bool) {
        self.a
            .fail_reads(&scope(b), if failing { u32::MAX } else { 0 });
    }

    fn beat(&self, held: &[Box<dyn HeldLease>], by: Duration) {
        self.c.advance(by);
        let _ = self.a.fence_pass(&keys(held));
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

/// A record that cannot be read withdraws that branch's trust alone (spec 4 §4.9.3 step 2,
/// ruling of 2026-11-26): its fences refuse (`transient`) while the others pass; once a pass
/// reads it held again, it is trusted again.
fn an_unreadable_record_withdraws_that_branchs_trust_only(f: &dyn Fixture) {
    let held = take_n(f, 2);
    f.fail_reads("br1", true);
    f.beat(&held, s(5));
    let io = f.io();
    assert_eq!(held[0].check_recent(WINDOW).unwrap(), held[0].epoch());
    assert_eq!(f.io(), io, "main trusts the pass");
    let refused = held[1].check_recent(WINDOW).unwrap_err();
    assert!(refused.transient, "{refused:?}");
    assert!(held[1].check().unwrap_err().transient);
    assert_eq!(held[1].quick_check().unwrap(), held[1].epoch(), "not lost");
    f.fail_reads("br1", false);
    f.beat(&held, s(5));
    let io = f.io();
    assert_eq!(held[1].check_recent(WINDOW).unwrap(), held[1].epoch());
    assert_eq!(f.io(), io, "br1 trusts the pass that read it held again");
}

/// A branch no pass has read held for 2×TTL (from its acquisition here) is lost alone
/// (`LEASE_LOST`, not transient); the others stay held at their epochs.
fn unread_for_two_ttl_lost_alone(f: &dyn Fixture) {
    let held = take_n(f, 3);
    f.fail_reads("br1", true);
    for _ in 0..3 {
        f.beat(&held, s(5));
        assert!(held[1].check_recent(WINDOW).unwrap_err().transient);
        assert!(held[1].quick_check().is_ok(), "15 s: not lost yet");
    }
    f.beat(&held, s(5));
    let lost = held[1].check_recent(WINDOW).unwrap_err();
    assert!(!lost.transient, "{lost:?}");
    assert!(lost.reason.contains("2×TTL"), "{lost:?}");
    assert_eq!(lost.kind, fin_store::lease::LostKind::Bound);
    assert!(!held[1].quick_check().unwrap_err().transient);
    let code = fin_core::CoreError::from(lost).code;
    assert_eq!(code, "LEASE_LOST");
    for i in [0, 2] {
        assert_eq!(held[i].check().unwrap(), held[i].epoch());
        assert_eq!(held[i].quick_check().unwrap(), held[i].epoch());
    }
    // Read held again, it stays lost.
    f.fail_reads("br1", false);
    f.beat(&held, s(5));
    assert!(!held[1].check_recent(WINDOW).unwrap_err().transient);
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
    an_unreadable_record_withdraws_its_branchs_trust_only =>
        an_unreadable_record_withdraws_that_branchs_trust_only;
    a_branch_unread_for_two_ttl_is_lost_alone => unread_for_two_ttl_lost_alone;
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

/// A record of one branch that cannot be read fails no beat (ruling of 2026-11-26): the beat
/// passes and stays live past 2×TTL, the other branches keep writing; that branch alone is lost
/// at 2×TTL.
#[test]
fn an_unreadable_branch_in_the_beat_fails_no_beat() {
    let f = folder();
    let held = take_n(&f, 2);
    let t = table(&*held[0]);
    let (beats, failed) = (t.beats(), t.failed_beats());
    f.fail_reads("br1", true);
    for _ in 0..8 {
        beat_after(&f.c, &t, s(5));
        assert_eq!(held[0].check_recent(WINDOW).unwrap(), held[0].epoch());
    }
    assert!(t.lost().is_none(), "fenced: {:?}", t.lost());
    assert_eq!((t.beats(), t.failed_beats()), (beats + 8, failed));
    assert!(
        !held[1].quick_check().unwrap_err().transient,
        "br1 lost alone"
    );
    assert_eq!(held[0].check().unwrap(), held[0].epoch());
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

// --- review fixes: let-go entries, a pass outliving a failed beat, a fresh check's cost ------

/// Waits (real time, up to 5 s) until `f` holds.
fn eventually(what: &str, f: impl Fn() -> bool) {
    let until = std::time::Instant::now() + s(5);
    while !f() {
        assert!(std::time::Instant::now() < until, "timed out: {what}");
        std::thread::sleep(ms(2));
    }
}

/// Overwrites `b`'s record with `bytes`, in place.
fn overwrite(f: &Folder, b: &str, bytes: &[u8]) {
    let path = f.leases().join(names::branch_record(b));
    fin_store::fsio::write_in_place(&path, bytes).unwrap();
}

/// A let-go lease's record that no pass can read protects nothing (no fence of it remains): it
/// fails no beat, so the table outlives its self-fence deadline (2×TTL) with main held. Its
/// release waits: the damage is no write of ours, so nothing is written over it.
#[test]
fn a_let_go_branchs_unreadable_record_fails_no_beat() {
    let f = folder();
    let mut held = take_n(&f, 2);
    let t = table(&*held[0]);
    let br1 = held.pop().unwrap();
    let fence = br1.fence();
    drop(br1);
    let path = f.leases().join(names::branch_record("br1"));
    let mut bytes = fs::read(&path).unwrap();
    bytes[10] ^= 0xff;
    overwrite(&f, "br1", &bytes);
    drop(fence);
    let failed = t.failed_beats();
    for _ in 0..12 {
        beat_after(&f.c, &t, s(5));
    }
    assert!(t.lost().is_none(), "fenced: {:?}", t.lost());
    assert_eq!(t.failed_beats(), failed, "no beat failed");
    assert_eq!(held[0].check().unwrap(), held[0].epoch());
    assert_eq!(
        (t.released(), t.held()),
        (0, 2),
        "br1 waits, nothing written"
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

/// Our own release torn (#55, §3.5): a record whose every byte is the lease's record or that
/// record released is mended by step 5, written released, and another server takes it at once.
#[test]
fn a_let_go_release_torn_by_our_own_write_is_mended() {
    let f = folder();
    let mut held = take_n(&f, 2);
    let t = table(&*held[0]);
    let br1 = held.pop().unwrap();
    let fence = br1.fence();
    drop(br1);
    let mine = f.record("br1");
    let mut released = mine.clone();
    released.released = true;
    let (old, new) = (
        record::encode_branch(&mine),
        record::encode_branch(&released),
    );
    let cut = old.iter().zip(&new).position(|(o, n)| o != n).unwrap() + 1;
    let mut torn = old.to_vec();
    torn[..cut].copy_from_slice(&new[..cut]);
    assert!(
        record::decode_branch(&torn).is_none(),
        "the mix must not decode"
    );
    overwrite(&f, "br1", &torn);
    drop(fence);
    eventually("step 5 mends br1's release", || t.released() == 1);
    assert_eq!(f.record("br1"), released);
    assert_eq!((t.held(), t.let_go_not_ours()), (1, 0));
    assert!(t.lost().is_none());
}

/// A let-go lease whose record another server took before step 5 came to release it is counted
/// apart from the releases written: nothing of ours was written.
#[test]
fn a_let_go_lease_taken_before_its_release_is_not_counted_released() {
    let f = folder();
    let mut held = take_n(&f, 2);
    let t = table(&*held[0]);
    let br1 = held.pop().unwrap();
    let fence = br1.fence();
    drop(br1);
    f.rival_takes("br1");
    let rival = f.record("br1");
    // No beat (the clock stands still): step 5 is the first to look.
    drop(fence);
    eventually("step 5 drops br1", || t.held() == 1);
    assert_eq!((t.released(), t.let_go_not_ours()), (0, 1));
    assert_eq!(f.record("br1"), rival);
}

/// A let-go lease a pass found evidence against leaves nothing behind: its `Drop` already ran,
/// so no one would ever clear an eviction kept for it.
#[test]
fn a_let_go_lease_evicted_by_a_pass_keeps_no_eviction() {
    let f = folder();
    let mut held = take_n(&f, 2);
    let t = table(&*held[0]);
    let br1 = held.pop().unwrap();
    let fence = br1.fence();
    drop(br1);
    f.rival_takes("br1");
    beat_after(&f.c, &t, s(5));
    assert_eq!(t.held(), 1);
    assert_eq!(t.evictions_for_test(), 0);
    drop(fence);
}

/// §3.5: after a failed beat the next commit runs a full check, including when a pass was still
/// running as the beat failed: that pass is not stored as trust. The beat fails from inside the
/// pass (a test hook between its I/O and its storing), so the order is fixed.
#[test]
fn a_pass_running_when_the_beat_failed_is_not_trusted() {
    let f = folder();
    let held = take_n(&f, 2);
    let t = table(&*held[0]);
    beat_after(&f.c, &t, s(5));
    // Past the beat's pass's window, so main's next check_recent runs a pass of its own.
    f.c.advance(s(2));
    let (t2, c2) = (t.clone(), f.c.clone());
    t.during_next_pass(move || {
        t2.fail_beats(1);
        beat_after(&c2, &t2, s(5));
    });
    let failed = t.failed_beats();
    assert_eq!(held[0].check_recent(WINDOW).unwrap(), held[0].epoch());
    assert_eq!(
        t.failed_beats(),
        failed + 1,
        "the beat failed during the pass"
    );
    let io = f.io();
    assert!(held[0].check_recent(s(10)).is_ok());
    assert_eq!(
        f.io().0 - io.0,
        1,
        "trusted a pass running when the beat failed"
    );
}

/// A fresh check (`check`, no `max_age`) passes its own lease and the listing only: the
/// table-wide pass is for `check_recent` and the beat.
fn a_fresh_check_reads_its_own_record_only(f: &dyn Fixture) {
    let held = take_n(f, 5);
    let (l0, r0) = f.io();
    assert_eq!(held[2].check().unwrap(), held[2].epoch());
    let (l1, r1) = f.io();
    assert_eq!((l1 - l0, r1 - r0), (1, 1), "one listing, one record read");
}

#[test]
fn a_fresh_check_reads_its_own_record_only_on_the_folder() {
    a_fresh_check_reads_its_own_record_only(&folder());
}

#[test]
fn a_fresh_check_reads_its_own_record_only_on_the_double() {
    a_fresh_check_reads_its_own_record_only(&mem());
}

// --- the per-branch rule for a record that cannot be read (ruling of 2026-11-26) -------------

/// `b`'s record torn as our own write landing in part: the first bytes of it released, the
/// rest of it held (it does not decode).
fn torn_ours(f: &Folder, b: &str) -> Vec<u8> {
    let mine = f.record(b);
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
    assert!(
        record::decode_branch(&torn).is_none(),
        "the mix must not decode"
    );
    torn
}

/// Our own held record torn (§3.5's #55 exception): the beat's pass writes it back held, the
/// branch stays trusted and no beat fails.
#[test]
fn our_own_torn_held_record_is_mended_by_the_pass() {
    let f = folder();
    let held = take_n(&f, 2);
    let t = table(&*held[0]);
    let mine = f.record("br1");
    overwrite(&f, "br1", &torn_ours(&f, "br1"));
    let failed = t.failed_beats();
    beat_after(&f.c, &t, s(5));
    assert_eq!(f.record("br1"), mine, "written back held");
    assert_eq!(t.failed_beats(), failed);
    let io = f.io();
    assert_eq!(held[1].check_recent(WINDOW).unwrap(), held[1].epoch());
    assert_eq!(f.io(), io, "trusted: the pass read it held");
}

/// A record torn by another server's write (not every byte ours) is never written over: the
/// branch refuses (`transient`), and at 2×TTL it is lost alone. Its release waits until the
/// lease is dropped and the record reads as ours again, and is then written by step 5.
#[test]
fn a_branch_lost_unread_is_released_once_its_record_reads_ours_again() {
    let f = folder();
    let mut held = take_n(&f, 2);
    let t = table(&*held[0]);
    let path = f.leases().join(names::branch_record("br1"));
    let good = fs::read(&path).unwrap();
    let mut bad = good.clone();
    bad[10] ^= 0xff;
    overwrite(&f, "br1", &bad);
    beat_after(&f.c, &t, s(5));
    assert!(held[1].check_recent(WINDOW).unwrap_err().transient);
    for _ in 0..4 {
        beat_after(&f.c, &t, s(5));
    }
    assert!(
        !held[1].quick_check().unwrap_err().transient,
        "lost at 2×TTL"
    );
    assert_eq!(t.held(), 2, "kept, owed a release");
    let br1 = held.pop().unwrap();
    let fence = br1.fence();
    drop(br1);
    beat_after(&f.c, &t, s(5));
    drop(fence);
    for _ in 0..3 {
        beat_after(&f.c, &t, s(5));
    }
    assert_eq!(fs::read(&path).unwrap(), bad, "nothing written over it");
    assert_eq!((t.released(), t.held()), (0, 2));
    overwrite(&f, "br1", &good);
    // Step 5's next try (1 s after the last).
    f.c.advance(s(2));
    eventually("step 5 releases br1", || t.released() == 1);
    assert!(f.record("br1").released);
    assert_eq!(t.held(), 1);
    assert!(t.lost().is_none());
    assert_eq!(held[0].check().unwrap(), held[0].epoch());
}

// --- a mend racing another server's takeover, step 5, or its own lease's check ---------------

/// Another server's confirmed takeover (a claim above our epoch, then its record) landing
/// between a mend's claim check and its write: the mend writes over that record, so the pass
/// must not trust the branch. It re-checks the claims after its write (§3.5 step 5).
#[test]
fn a_takeover_during_our_mend_is_not_trusted() {
    let f = folder();
    let held = take_n(&f, 2);
    let t = table(&*held[0]);
    let e = held[1].epoch();
    overwrite(&f, "br1", &torn_ours(&f, "br1"));
    let leases = f.leases();
    t.before_next_mend_write(move || {
        let other = names::own_id(PROJECT, OTHER);
        let claim = names::Claims::Branch("br1").name(e + 1);
        fs::write(leases.join(claim), other.as_bytes()).unwrap();
        let r = BranchRecord::new(&other, RUN_B, e + 1, &other, 0);
        let path = leases.join(names::branch_record("br1"));
        fin_store::fsio::write_in_place(&path, &record::encode_branch(&r)).unwrap();
    });
    beat_after(&f.c, &t, s(5));
    assert_eq!(f.record("br1").epoch, e, "our mend wrote over the takeover");
    assert!(
        held[1].check_recent(WINDOW).is_err(),
        "trusted a branch another server claimed above us while we mended it"
    );
}

/// A pass mending a lease's record (it saw the lease held) while the lease is dropped and
/// step 5 comes to release it: the release waits for the mend (the lease's `io`), so the
/// record ends released, never written back held with no entry left to release it.
#[test]
fn a_release_waits_for_a_mend_of_its_lease() {
    let f = folder();
    let mut held = take_n(&f, 2);
    let t = table(&*held[0]);
    overwrite(&f, "br1", &torn_ours(&f, "br1"));
    // Past the beat's pass's window: main's check_recent runs a pass over the table.
    f.c.advance(s(2));
    let br1 = held.pop().unwrap();
    let t2 = t.clone();
    t.before_next_mend_write(move || {
        drop(br1);
        // Step 5 (the beat thread, every poll) releases br1 unless it waits for this mend.
        let until = std::time::Instant::now() + ms(300);
        while t2.released() == 0 && std::time::Instant::now() < until {
            std::thread::sleep(ms(2));
        }
    });
    assert_eq!(held[0].check_recent(WINDOW).unwrap(), held[0].epoch());
    eventually("step 5 releases br1", || t.released() == 1);
    assert!(
        f.record("br1").released,
        "written back held after its release"
    );
    assert_eq!(t.held(), 1);
}

/// A lease's own check holds its `io` through its pass, which still mends the lease's own torn
/// record (a busy lease is left to a later pass only when the business is someone else's).
#[test]
fn a_lease_s_own_check_mends_its_torn_record() {
    let f = folder();
    let held = take_n(&f, 2);
    let mine = f.record("br1");
    overwrite(&f, "br1", &torn_ours(&f, "br1"));
    assert_eq!(held[1].check().unwrap(), held[1].epoch());
    assert_eq!(f.record("br1"), mine, "a fresh check wrote it back held");
    overwrite(&f, "br1", &torn_ours(&f, "br1"));
    f.c.advance(s(2));
    assert_eq!(held[1].check_recent(WINDOW).unwrap(), held[1].epoch());
    assert_eq!(f.record("br1"), mine, "check_recent wrote it back held");
}

/// Our own torn held record beside a claim above our epoch, even an old one (an acquirer that
/// crashed long ago, which loses no lease): never written over (ported from the project
/// lease's `lease_torn` when it went).
#[test]
fn our_own_torn_record_is_not_mended_beside_a_claim_above() {
    let f = folder();
    let held = take_n(&f, 2);
    let t = table(&*held[0]);
    let torn = torn_ours(&f, "br1");
    overwrite(&f, "br1", &torn);
    let claim = f
        .leases()
        .join(names::Claims::Branch("br1").name(held[1].epoch() + 1));
    fs::write(&claim, names::own_id(PROJECT, OTHER)).unwrap();
    fs::File::options()
        .write(true)
        .open(&claim)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - s(100))
        .unwrap();
    beat_after(&f.c, &t, s(5));
    let path = f.leases().join(names::branch_record("br1"));
    assert_eq!(fs::read(path).unwrap(), torn, "never written over");
    assert!(held[1].check_recent(WINDOW).is_err());
}

/// An empty held record (damage no write of ours could leave) is never written over by a pass.
#[test]
fn an_empty_held_record_is_not_mended() {
    let f = folder();
    let held = take_n(&f, 2);
    let t = table(&*held[0]);
    overwrite(&f, "br1", b"");
    let path = f.leases().join(names::branch_record("br1"));
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(0)
        .unwrap();
    beat_after(&f.c, &t, s(5));
    beat_after(&f.c, &t, s(5));
    assert_eq!(fs::read(path).unwrap(), b"");
    assert!(held[1].check_recent(WINDOW).is_err());
}

/// `Handle::during_next_fence_pass` (xhost's `check` stall: a write in flight) waits for a pass
/// a lease's own fence runs: the beat's pass leaves it armed.
#[test]
fn a_fence_pass_hook_lands_on_a_fence_s_pass_not_the_beat_s() {
    let f = folder();
    let held = take_n(&f, 1);
    let t = table(&*held[0]);
    let ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = ran.clone();
    t.during_next_fence_pass(move || flag.store(true, std::sync::atomic::Ordering::SeqCst));
    beat_after(&f.c, &t, s(5));
    assert!(
        !ran.load(std::sync::atomic::Ordering::SeqCst),
        "not the beat's pass"
    );
    assert_eq!(held[0].check(), Ok(held[0].epoch()));
    assert!(
        ran.load(std::sync::atomic::Ordering::SeqCst),
        "the fence's own pass"
    );
}
