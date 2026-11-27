//! `LeaseAuthority` and the local `FolderLeaseAuthority` through the traits only (arch D55,
//! plan `2026-11-23-arch-store-seam.md` Task 6), and the store's view of no lease and of a
//! test lease, which must answer exactly as `StoreLease`'s variants did.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::{
    FixedLease, FolderLeaseAuthority, HeldLease, Holder, LeaseAuthority, LeaseContender, LeaseScope,
};
use crate::export::StoreLeases;
use crate::lease::branch::BranchLease;
use crate::lease::{FakeClock, LeaseLost, LeaseState, LostKind, Params, names};
use crate::storage_kind::StorageKind;

const A: &str = "servera";
const B: &str = "serverb";

fn s(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn folder() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dot = tmp.path().join(".finisher");
    std::fs::create_dir(&dot).unwrap();
    (tmp, dot)
}

fn params(clock: &Arc<FakeClock>) -> Params {
    Params {
        clock: clock.clone(),
        poll: ms(2),
        ..Params::for_kind(StorageKind::Local)
    }
}

fn authority(dot: &std::path::Path, clock: &Arc<FakeClock>) -> Arc<dyn LeaseAuthority> {
    Arc::new(FolderLeaseAuthority::new(dot, params(clock)).for_project("p"))
}

fn main() -> LeaseScope {
    LeaseScope::Branch("main".into())
}

fn contender(auth: &Arc<dyn LeaseAuthority>, id: &str) -> Box<dyn LeaseContender> {
    auth.contender(&main(), &Holder::new(id))
}

fn acquire(c: &mut dyn LeaseContender) -> Result<Box<dyn HeldLease>, LeaseState> {
    c.try_acquire(&mut || Ok(0))
}

fn held_elsewhere(r: Result<Box<dyn HeldLease>, LeaseState>) -> Option<i64> {
    match r {
        Err(LeaseState::HeldElsewhere { age_server_ms, .. }) => age_server_ms,
        other => panic!("expected HeldElsewhere, got {other:?}"),
    }
}

#[test]
fn the_folder_authority_acquires_checks_and_releases() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let auth = authority(&dot, &c);
    let mut a = contender(&auth, A);
    let held = acquire(a.as_mut()).unwrap();
    assert_eq!(held.epoch(), 1);
    assert_eq!(held.check(), Ok(1));
    assert_eq!(held.quick_check(), Ok(1));
    assert_eq!(held.check_recent(s(1)), Ok(1));
    assert_eq!(held.state(), LeaseState::Held { epoch: 1 });
    assert_eq!(held.previous().record, None);
    assert!(held.as_any().is::<BranchLease>(), "the local lease");
    assert!(auth.observe(&main()).record_present);
    assert!(!auth.observe(&LeaseScope::Project).record_present);
    assert!(held.release());
    let mut b = contender(&auth, B);
    let next = acquire(b.as_mut()).unwrap();
    assert_eq!(next.epoch(), 2, "taken at once, at a fresh epoch");
    assert_eq!(next.previous().record, Some(names::own_id("p", A)));
}

#[test]
fn observing_writes_nothing() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let auth = authority(&dot, &c);
    assert!(!auth.observe(&LeaseScope::Project).record_present);
    assert!(!auth.observe(&main()).record_present);
    assert_eq!(std::fs::read_dir(&dot).unwrap().count(), 0);
}

#[test]
fn a_second_contender_sees_held_until_the_holder_releases() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let auth = authority(&dot, &c);
    let a = acquire(contender(&auth, A).as_mut()).unwrap();
    let mut b = contender(&auth, B);
    held_elsewhere(acquire(b.as_mut()));
    assert!(a.release());
    assert_eq!(acquire(b.as_mut()).unwrap().epoch(), 2);
}

/// The project scope (`lease.json`) is only observed now: a contender for it refuses, writing
/// nothing.
#[test]
fn a_project_contender_refuses() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let auth = authority(&dot, &c);
    let mut p = auth.contender(&LeaseScope::Project, &Holder::new(A));
    assert!(matches!(acquire(p.as_mut()), Err(LeaseState::Lost { .. })));
    let refused = p.takeover(true, &mut || Ok(0)).unwrap_err();
    assert_eq!(refused.details["reason"], "UNAVAILABLE", "{refused:?}");
    assert_eq!(std::fs::read_dir(&dot).unwrap().count(), 0);
}

#[test]
fn a_relaying_holder_names_the_device_in_its_record_and_claims_as_itself() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let auth = authority(&dot, &c);
    // Not a device hash: refused, nothing written (a raw id never reaches the folder).
    let mut raw = auth.contender(&main(), &Holder::new(A).relaying(B));
    assert!(matches!(
        acquire(raw.as_mut()),
        Err(LeaseState::Lost { .. })
    ));
    assert_eq!(std::fs::read_dir(&dot).unwrap().count(), 0);
    let device = names::own_id("p", B);
    let mut a = auth.contender(&main(), &Holder::new(A).relaying(&device));
    let held = acquire(a.as_mut()).unwrap();
    assert_eq!(held.relay_for(), Some(device.as_str()));
    let path = dot
        .join(names::LEASES_DIR)
        .join(names::branch_record("main"));
    let r = super::super::record::decode_branch(&std::fs::read(path).unwrap()).unwrap();
    let own = names::own_id("p", A);
    assert_eq!(r.relay_for.as_deref(), Some(device.as_str()));
    assert_eq!(
        (r.server_id.as_str(), r.holder.as_str()),
        (own.as_str(), own.as_str())
    );
    // Released, the next ordinary holder's lease names nobody.
    assert!(held.release());
    let mut b = contender(&auth, A);
    let again = acquire(b.as_mut()).unwrap();
    assert_eq!(again.relay_for(), None);
}

#[test]
fn a_takeover_goes_through_the_contender() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let auth = authority(&dot, &c);
    let a = acquire(contender(&auth, A).as_mut()).unwrap();
    let mut b = contender(&auth, B);
    let refused = b.takeover(false, &mut || Ok(0)).unwrap_err();
    assert_eq!(refused.code, "LEASE_TAKEOVER_REFUSED");
    assert_eq!(refused.details["reason"], "HELD");
    drop(a);
}

#[test]
fn segment_epochs_that_rise_between_two_attempts_raise_the_next_claim() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let auth = authority(&dot, &c);
    let mut a = contender(&auth, A);
    let asked = AtomicUsize::new(0);
    let mut floor = 5;
    let mut ask = || {
        asked.fetch_add(1, Ordering::SeqCst);
        Ok(floor)
    };
    let first = a.try_acquire(&mut ask).unwrap();
    assert_eq!(first.epoch(), 6, "above the segment epochs");
    assert!(first.release());
    floor = 40;
    let mut ask = || {
        asked.fetch_add(1, Ordering::SeqCst);
        Ok(floor)
    };
    let second = a.try_acquire(&mut ask).unwrap();
    assert_eq!(second.epoch(), 41, "the floor is asked again, not kept");
    assert_eq!(asked.load(Ordering::SeqCst), 2, "once per claim");
}

/// A floor that cannot be read in full (a segment listing cut short) refuses the claim with
/// `Lost` and claims nothing; the next attempt, with a floor, claims above it (plan 7.2).
#[test]
fn a_floor_that_fails_refuses_the_claim_and_the_next_attempt_claims() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let auth = authority(&dot, &c);
    let mut a = contender(&auth, A);
    let mut cut = || Err(LeaseLost::unsure("the segments cannot be listed in full"));
    match a.try_acquire(&mut cut) {
        Err(LeaseState::Lost { reason, .. }) => assert!(reason.contains("segments"), "{reason}"),
        other => panic!("{other:?}"),
    }
    let claims: Vec<_> = std::fs::read_dir(dot.join(names::LEASES_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("main.claim-"))
        .collect();
    assert!(claims.is_empty(), "{claims:?}");
    let refused = a.takeover(true, &mut cut).unwrap_err();
    assert_eq!(refused.details["reason"], "UNAVAILABLE", "{refused:?}");
    let held = a.try_acquire(&mut || Ok(5)).unwrap();
    assert_eq!(held.epoch(), 6);
}

fn one(lease: FixedLease) -> StoreLeases {
    let mut l = StoreLeases::default();
    l.insert("b", Box::new(lease));
    l
}

#[test]
fn a_branch_not_held_is_refused_with_its_name() {
    let none = StoreLeases::default();
    let fence = none.fence("b");
    for r in [
        none.check("b"),
        none.quick_check("b"),
        none.fence_write("b", s(1)).map(|f| f.epoch()),
        fence.check(),
        fence.quick_check(),
    ] {
        let e = r.unwrap_err();
        assert_eq!(e.code, "LEASE_LOST");
        let why = "this server does not hold the lease of branch b";
        assert_eq!(e.message, format!("the lease is lost: {why}"));
        assert_eq!(e.details["cause"], why);
    }
    assert!(fence.is_current(&StoreLeases::default()));
    assert!(!fence.is_current(&one(FixedLease::new(1, true))));
}

#[test]
fn the_fixed_lease_checks_as_before() {
    let held = one(FixedLease::new(7, true));
    for r in [
        held.check("b"),
        held.quick_check("b"),
        held.fence_write("b", s(1)).map(|f| f.epoch()),
        held.fence("b").check(),
        held.fence("b").quick_check(),
    ] {
        assert_eq!(r.unwrap(), 7);
    }
    assert!(
        held.check("c").is_err(),
        "another branch's lease answers nothing"
    );
    let lost = one(FixedLease::new(7, false));
    for r in [
        lost.check("b"),
        lost.quick_check("b"),
        lost.fence_write("b", s(1)).map(|f| f.epoch()),
        lost.fence("b").check(),
        lost.fence("b").quick_check(),
    ] {
        let e = r.unwrap_err();
        assert_eq!(e.message, "the lease is lost: the test lease is lost");
    }
    let lease = |epoch, held| FixedLease::new(epoch, held);
    assert_eq!(lease(7, true).state(), LeaseState::Held { epoch: 7 });
    assert_eq!(
        lease(7, false).state(),
        LeaseState::lost(LostKind::Evidence, "the test lease is lost")
    );
    // A fence of a test lease is current for any test lease with the same values (as the
    // variants compared), never for no lease or another epoch.
    let fence = held.fence("b");
    assert!(fence.is_current(&one(lease(7, true))));
    assert!(!fence.is_current(&one(lease(7, false))));
    assert!(!fence.is_current(&one(lease(8, true))));
    assert!(!fence.is_current(&StoreLeases::default()));
}

/// `LeaseScope::Branch` through the traits (U2 stage 3 Task 2): the folder authority, given
/// the project id, hands out a branch contender whose held lease fences, gives a fence for
/// its own lease only, and releases; a branch's lease never answers for another's.
#[test]
fn a_branch_scope_goes_through_the_traits() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let auth: Arc<dyn LeaseAuthority> =
        Arc::new(FolderLeaseAuthority::new(&dot, params(&c)).for_project("p"));
    let who = Holder::new(A);
    let main = LeaseScope::Branch("main".into());
    let mut k = auth.contender(&main, &who);
    let held = acquire(k.as_mut()).unwrap();
    assert_eq!((held.epoch(), held.check()), (1, Ok(1)));
    let fence = held.fence();
    assert!(fence.is(held.as_ref()));
    let br1 = auth
        .contender(&LeaseScope::Branch("br1".into()), &who)
        .try_acquire(&mut || Ok(0))
        .unwrap();
    assert!(!fence.is(br1.as_ref()), "another branch's lease");
    // Not a branch id: refused, nothing written.
    let bad = auth
        .contender(&LeaseScope::Branch("lease".into()), &who)
        .try_acquire(&mut || Ok(0));
    assert!(matches!(bad, Err(LeaseState::Lost { .. })));
    assert!(held.release());
    assert!(fence.check().is_err(), "a released lease's fence refuses");
    let other = auth
        .contender(&main, &Holder::new(B))
        .try_acquire(&mut || Ok(0))
        .unwrap();
    assert_eq!(other.epoch(), 2);
}
