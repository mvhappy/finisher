//! `LeaseAuthority` and the local `FolderLeaseAuthority` through the traits only (arch D55,
//! plan `2026-11-23-arch-store-seam.md` Task 6), and the store's view of no lease and of a
//! test lease, which must answer exactly as `StoreLease`'s variants did.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::{
    FixedLease, FolderLeaseAuthority, HeldLease, Holder, LeaseAuthority, LeaseContender, LeaseScope,
};
use crate::export::StoreLease;
use crate::lease::{FakeClock, HangPoint, Lease, LeaseLost, LeaseState, Params, ServerLock};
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
    Arc::new(FolderLeaseAuthority::new(dot, params(clock), None))
}

fn contender(auth: &Arc<dyn LeaseAuthority>, id: &str) -> Box<dyn LeaseContender> {
    auth.contender(
        &LeaseScope::Project,
        &Holder::new(id, format!("holder {id}")),
    )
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

fn read_record(dot: &std::path::Path) -> crate::lease::record::LeaseRecord {
    let bytes = std::fs::read(dot.join(crate::lease::record::FILE)).unwrap();
    crate::lease::record::decode(&bytes).expect("a valid record")
}

fn heartbeat_in_record(dot: &std::path::Path) -> u64 {
    read_record(dot).heartbeat
}

/// Polls `f` in real time for up to 3 s.
fn eventually(what: &str, mut f: impl FnMut() -> bool) {
    let until = Instant::now() + s(3);
    while Instant::now() < until {
        if f() {
            return;
        }
        std::thread::sleep(ms(2));
    }
    panic!("timed out waiting for {what}");
}

fn let_go() -> LeaseLost {
    LeaseLost {
        transient: false,
        reason: "this server let the lease go".to_string(),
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
    assert!(held.as_any().is::<Lease>(), "the local lease");
    assert!(auth.observe(&LeaseScope::Project).record_present);
    assert!(held.release());
    let mut b = contender(&auth, B);
    let next = acquire(b.as_mut()).unwrap();
    assert_eq!(next.epoch(), 2, "taken at once, at a fresh epoch");
    assert_eq!(next.previous().record.as_deref(), Some(A));
}

#[test]
fn observing_writes_nothing() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let auth = authority(&dot, &c);
    assert!(!auth.observe(&LeaseScope::Project).record_present);
    assert_eq!(std::fs::read_dir(&dot).unwrap().count(), 0);
}

#[test]
fn a_second_contender_sees_held_then_stale() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let auth = authority(&dot, &c);
    drop(acquire(contender(&auth, A).as_mut()).unwrap());
    let mut b = contender(&auth, B);
    held_elsewhere(acquire(b.as_mut())); // B starts watching
    c.advance(s(44));
    let age = held_elsewhere(acquire(b.as_mut()));
    assert!(
        age.is_some_and(|a| (43_000..45_000).contains(&a)),
        "{age:?}"
    );
    c.advance(s(2));
    held_elsewhere(acquire(b.as_mut())); // the first stale probe
    c.advance(ms(4_900));
    held_elsewhere(acquire(b.as_mut())); // 4.9 s later: not yet
    c.advance(ms(100));
    let l = acquire(b.as_mut()).unwrap();
    assert_eq!(l.epoch(), 2);
    assert_eq!(read_record(&dot).server_id, B);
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
    let mut cut = || {
        Err(LeaseLost {
            transient: true,
            reason: "the segments cannot be listed in full".to_string(),
        })
    };
    match a.try_acquire(&mut cut) {
        Err(LeaseState::Lost { reason }) => assert!(reason.contains("segments"), "{reason}"),
        other => panic!("{other:?}"),
    }
    let claims: Vec<_> = std::fs::read_dir(&dot)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("lease.claim-"))
        .collect();
    assert!(claims.is_empty(), "{claims:?}");
    let refused = a.takeover(true, &mut cut).unwrap_err();
    assert_eq!(refused.details["reason"], "UNAVAILABLE", "{refused:?}");
    let held = a.try_acquire(&mut || Ok(5)).unwrap();
    assert_eq!(held.epoch(), 6);
}

#[test]
fn none_is_not_held_with_todays_reason() {
    let none = StoreLease::default();
    let fence = none.fence();
    for r in [
        none.check(),
        none.quick_check(),
        none.check_recent(s(1)),
        fence.check(),
        fence.quick_check(),
    ] {
        let e = r.unwrap_err();
        assert_eq!(e.code, "LEASE_LOST");
        assert_eq!(
            e.message,
            "the lease is lost: this server does not hold the lease"
        );
        assert_eq!(e.details["cause"], "this server does not hold the lease");
    }
    assert!(fence.is_current(&StoreLease::default()));
    assert!(!fence.is_current(&StoreLease::held(Box::new(FixedLease::new(1, true)))));
}

#[test]
fn the_fixed_lease_checks_as_before() {
    let held = StoreLease::held(Box::new(FixedLease::new(7, true)));
    for r in [
        held.check(),
        held.quick_check(),
        held.check_recent(s(1)),
        held.fence().check(),
        held.fence().quick_check(),
    ] {
        assert_eq!(r.unwrap(), 7);
    }
    let lost = StoreLease::held(Box::new(FixedLease::new(7, false)));
    for r in [
        lost.check(),
        lost.quick_check(),
        lost.check_recent(s(1)),
        lost.fence().check(),
        lost.fence().quick_check(),
    ] {
        let e = r.unwrap_err();
        assert_eq!(e.message, "the lease is lost: the test lease is lost");
    }
    let lease = |epoch, held| FixedLease::new(epoch, held);
    assert_eq!(lease(7, true).state(), LeaseState::Held { epoch: 7 });
    assert_eq!(
        lease(7, false).state(),
        LeaseState::Lost {
            reason: "the test lease is lost".to_string()
        }
    );
    // A fence of a test lease is current for any test lease with the same values (as the
    // variants compared), never for no lease or another epoch.
    let fence = held.fence();
    assert!(fence.is_current(&StoreLease::held(Box::new(lease(7, true)))));
    assert!(!fence.is_current(&StoreLease::held(Box::new(lease(7, false)))));
    assert!(!fence.is_current(&StoreLease::held(Box::new(lease(8, true)))));
    assert!(!fence.is_current(&StoreLease::default()));
}

#[test]
fn dropping_the_owner_stops_the_beat_while_a_fence_is_out() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let auth = authority(&dot, &c);
    let held = acquire(contender(&auth, A).as_mut()).unwrap();
    let local = held.as_any().downcast_ref::<Lease>().unwrap();
    let hooks = local.hooks();
    c.advance(s(5));
    eventually("a heartbeat", || heartbeat_in_record(&dot) >= 1);
    let fence = held.fence();
    assert_eq!(fence.check(), Ok(1));
    assert!(fence.is(held.as_ref()));
    drop(held);
    hooks.wait_exited();
    let beats = heartbeat_in_record(&dot);
    for _ in 0..4 {
        c.advance(s(5));
        std::thread::sleep(ms(20));
    }
    assert_eq!(
        heartbeat_in_record(&dot),
        beats,
        "no beat after the owner dropped"
    );
    assert_eq!(fence.check(), Err(let_go()));
    assert_eq!(fence.quick_check(), Err(let_go()));

    // A check already running when the owner drops is refused when it returns.
    let (_t, dot) = folder();
    let auth = authority(&dot, &c);
    let held = acquire(contender(&auth, A).as_mut()).unwrap();
    let hooks = held.as_any().downcast_ref::<Lease>().unwrap().hooks();
    let fence = held.fence();
    hooks.hang(HangPoint::CheckAfterVerify);
    let running = std::thread::spawn(move || fence.check());
    hooks.wait_hung();
    drop(held);
    hooks.release();
    assert_eq!(running.join().unwrap(), Err(let_go()));
}

/// The server-data lock lives in the lease's shared state, which a fence shares (it is held
/// "as long as anything of this lease lives", `lease::server_lock`). A contender of this
/// process re-takes our own record at once all the same (the lock is busy only because of a
/// lease this process let go), so a fence left out never keeps the store from its lease; the
/// old fence refuses.
#[test]
fn a_local_contender_waiting_on_the_server_lock_proceeds_when_the_owner_drops_with_a_fence_out() {
    let (t, dot) = folder();
    let c = FakeClock::new();
    let lock = ServerLock {
        path: t.path().join("lease.lock"),
        shortcut: true,
    };
    let locked = |c: &Arc<FakeClock>| -> Arc<dyn LeaseAuthority> {
        Arc::new(FolderLeaseAuthority::new(
            &dot,
            params(c),
            Some(lock.clone()),
        ))
    };
    let held = acquire(contender(&locked(&c), A).as_mut()).unwrap();
    let fence = held.fence();
    drop(held);
    let mut again = contender(&locked(&c), A);
    let l = acquire(again.as_mut()).unwrap();
    assert_eq!(
        l.epoch(),
        2,
        "our own record re-taken at once, at a fresh epoch"
    );
    assert_eq!(fence.check(), Err(let_go()));
    assert!(!fence.is(l.as_ref()));
}

/// `LeaseScope::Branch` through the traits (U2 stage 3 Task 2): the folder authority, given
/// the project id, hands out a branch contender whose held lease fences, gives a fence for
/// its own lease only, and releases; a branch's lease never answers for another's.
#[test]
fn a_branch_scope_goes_through_the_traits() {
    let (_t, dot) = folder();
    let c = FakeClock::new();
    let auth: Arc<dyn LeaseAuthority> =
        Arc::new(FolderLeaseAuthority::new(&dot, params(&c), None).for_project("p"));
    let who = Holder::new(A, "holder a");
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
        .contender(&main, &Holder::new(B, "holder b"))
        .try_acquire(&mut || Ok(0))
        .unwrap();
    assert_eq!(other.epoch(), 2);
}
