//! The lease seam as the store uses it (#326, arch D55; plan `2026-11-23-arch-store-seam.md`
//! Task 7): the store is given its authority (`Backends::authority`), a creator's retry waits
//! on the authority, and an acquisition's segment floor that cannot be read in full refuses
//! the claim.

use crate::integration_support;
use crate::seam_support;

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

use fin_core::{CoreError, Rational};
use fin_store::lease::authority::{
    FolderLeaseAuthority, Holder, LeaseAuthority, LeaseContender, LeaseScope, Observed,
};
use fin_store::lease::{LeaseState, Params};
use fin_store::storage_kind::StorageKind;
use fin_store::{MAIN, OpenOptions, ReadOnlyReason, Store};
use integration_support::*;
use seam_support::mem_folder::MemFolder;
use seam_support::mem_lease::MemLeaseAuthority;
use seam_support::{Failing, ListingFault};

/// The folder's own authority, with every `observe` counted; `sees` false: it never sees a
/// record (a creator that never takes its lease).
#[derive(Debug)]
struct Observing {
    inner: FolderLeaseAuthority,
    observed: AtomicUsize,
    sees: bool,
}

impl Observing {
    fn new(e: &Env, dot: &Path, sees: bool) -> Arc<Observing> {
        let mut params = Params::for_kind(StorageKind::Local);
        params.clock = e.clock.clone();
        params.poll = Duration::from_millis(2);
        Arc::new(Observing {
            inner: FolderLeaseAuthority::new(dot, params),
            observed: AtomicUsize::new(0),
            sees,
        })
    }

    fn observed(&self) -> usize {
        self.observed.load(SeqCst)
    }
}

impl LeaseAuthority for Observing {
    fn contender(&self, scope: &LeaseScope, who: &Holder) -> Box<dyn LeaseContender> {
        self.inner.contender(scope, who)
    }

    fn observe(&self, scope: &LeaseScope) -> Observed {
        self.observed.fetch_add(1, SeqCst);
        let seen = self.inner.observe(scope);
        Observed {
            record_present: seen.record_present && self.sees,
        }
    }

    fn fence_pass(&self, held: &[(LeaseScope, u64)]) -> fin_store::lease::authority::FencePass {
        self.inner.fence_pass(held)
    }

    fn holder(&self, scope: &LeaseScope) -> fin_store::lease::authority::RecordHolder {
        self.inner.holder(scope)
    }
}

fn with_authority(e: &Env, authority: Arc<dyn LeaseAuthority>) -> OpenOptions {
    let mut opts = e.opts();
    opts.backends.authority = Some(authority);
    opts
}

fn create_keyed(e: &Env, server: &str, opts: OpenOptions) -> Store {
    Store::create_with(
        &e.data(server),
        &e.dir,
        "Demo",
        Rational::from_int(30),
        Some("k"),
        opts,
    )
    .map_err(CoreError::from)
    .unwrap()
}

/// A retry of a create that lands between the creator's project file and its lease waits on
/// the authority it was given (`LeaseAuthority::observe`), not on the folder's lease record:
/// it follows, and the creator keeps the lease.
#[test]
fn the_creators_retry_waits_on_the_authority() {
    let e = env();
    let auth = Observing::new(&e, &e.dir.join(".finisher"), true);
    let (creator, retry) = std::thread::scope(|s| {
        let creator = s.spawn(|| {
            fin_store::delay_next_create_start_for_test(Duration::from_millis(400));
            create_keyed(&e, "a", with_authority(&e, auth.clone()))
        });
        let retry = s.spawn(|| {
            while !e.dir.join("finisher.project.json").exists() {
                std::thread::sleep(Duration::from_millis(2));
            }
            create_keyed(&e, "b", with_authority(&e, auth.clone()))
        });
        (creator.join().unwrap(), retry.join().unwrap())
    });
    assert_eq!(retry.project_id(), creator.project_id());
    assert_eq!(creator.read_only(), None);
    assert_eq!(retry.read_only_for(MAIN), Some(ReadOnlyReason::LeaseHeld));
    assert!(auth.observed() > 1, "the retry polled the authority");
}

/// An authority that never sees the creator's lease: the retry waits the whole wait, then
/// opens as before the seam (here it follows the creator, who holds the lease).
#[test]
fn the_creators_retry_opens_when_the_wait_times_out() {
    let e = env();
    let creator = create_keyed(&e, "a", e.opts());
    let auth = Observing::new(&e, &e.dir.join(".finisher"), false);
    fin_store::creator_lease_wait_for_test(Duration::from_millis(150));
    let started = Instant::now();
    let retry = create_keyed(&e, "b", with_authority(&e, auth.clone()));
    assert!(started.elapsed() >= Duration::from_millis(150));
    assert!(auth.observed() > 1, "polled until the wait ran out");
    assert_eq!(retry.project_id(), creator.project_id());
    assert_eq!(retry.read_only_for(MAIN), Some(ReadOnlyReason::LeaseHeld));
}

/// Given an authority, a folder that is not a directory on this machine is served: the
/// project lives in memory, the lease beside it in a directory of its own, and the path the
/// store was given is never made.
#[test]
fn a_folder_elsewhere_is_served_when_an_authority_is_given() {
    let e = env();
    let dot = e.root.join("lease").join(".finisher");
    fs::create_dir_all(&dot).unwrap();
    let mem = Arc::new(MemFolder::new(Path::new("mem")));
    let mut opts = with_authority(&e, Observing::new(&e, &dot, true));
    opts.backends.folder = Some(mem.clone());
    let mut a = Store::create_with(
        &e.data("a"),
        &e.dir,
        "Demo",
        Rational::from_int(30),
        None,
        opts,
    )
    .map_err(CoreError::from)
    .unwrap();
    assert_eq!(held_epoch(&a), Some(1));
    commit(&mut a, "t0", vec![asset("/m/t0.mov")]);
    assert_eq!(e.flush(&mut a), 1);
    let files = mem.files();
    assert!(files.contains_key("finisher.project.json"), "{files:?}");
    let segs = files
        .keys()
        .filter(|k| k.starts_with(".finisher/segments/main/"))
        .count();
    assert_eq!(segs, 1, "{:?}", files.keys());
    assert!(
        dot.join("leases").join("main.json").is_file(),
        "the authority's record"
    );
    assert!(!e.dir.exists(), "the store's path was never made");
}

/// A server that wants the lease while a listing of the segments cannot be read in full
/// (`how`) refuses its claim with `Lost` instead of claiming above a floor that may be too low;
/// its next attempt, with whole listings, claims.
fn a_floor_that_cannot_be_read_refuses_the_claim(how: ListingFault) {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/t0.mov")]);
    assert_eq!(e.flush(&mut a), 1);
    let failing = Arc::new(Failing::local(&e.dir));
    let mut opts = e.opts();
    opts.backends.folder = Some(failing.clone());
    let mut b = Store::open_with(&e.data("b"), &e.dir, opts)
        .map_err(CoreError::from)
        .unwrap();
    assert_eq!(held_epoch(&b), None, "b follows");
    a.close().unwrap();
    failing.fault_segment_listings(Some(how));
    e.poll(&mut b);
    // An attempt, as a write's (U2 stage 3 Task 6: leases are acquired on demand).
    b.acquire_for_test(MAIN);
    assert_eq!(held_epoch(&b), None, "{how:?}: no claim on a partial floor");
    match b.lease_state() {
        LeaseState::Lost { reason, .. } => assert!(
            reason.contains("cannot list .finisher/segments") && reason.contains("permissions"),
            "{how:?}: {reason}"
        ),
        other => panic!("{how:?}: {other:?}"),
    }
    let refused = CoreError::from(b.takeover(true).unwrap_err());
    assert_eq!(refused.code, "LEASE_TAKEOVER_REFUSED", "{refused:?}");
    assert_eq!(
        refused.details["reason"], "UNAVAILABLE",
        "{how:?}: {refused:?}"
    );
    assert!(
        !e.dir.join(".finisher").join("lease.claim-2").exists(),
        "nothing claimed"
    );
    failing.fault_segment_listings(None);
    e.poll(&mut b);
    b.acquire_for_test(MAIN);
    assert_eq!(held_epoch(&b), Some(2), "{:?}", b.lease_state());
}

#[test]
fn a_segment_listing_cut_short_refuses_the_claim() {
    a_floor_that_cannot_be_read_refuses_the_claim(ListingFault::CutShort);
}

#[test]
fn a_segment_listing_that_fails_refuses_the_claim() {
    a_floor_that_cannot_be_read_refuses_the_claim(ListingFault::Fails);
}

#[test]
fn a_segments_directory_that_cannot_be_checked_refuses_the_claim() {
    a_floor_that_cannot_be_read_refuses_the_claim(ListingFault::Unvalidated);
}

#[test]
fn a_branch_whose_type_cannot_be_read_refuses_the_claim() {
    a_floor_that_cannot_be_read_refuses_the_claim(ListingFault::UnknownType);
}

/// The in-memory authority (plan Task 8) through the traits only: a second contender sees the
/// lease held elsewhere; the fence refuses once its owner is released; a released lease is
/// taken at once, above both the last epoch and the floor; the replaced holder is reported.
#[test]
fn the_mem_authority_acquires_fences_and_releases() {
    let e = env();
    let auth = MemLeaseAuthority::new(e.clock.clone());
    assert!(!auth.observe(&LeaseScope::Project).record_present);
    let mut a = auth.contender(&LeaseScope::Project, &Holder::new("a"));
    let mut b = auth.contender(&LeaseScope::Project, &Holder::new("b"));
    let held = a.try_acquire(&mut || Ok(0)).unwrap();
    assert_eq!((held.epoch(), held.check()), (1, Ok(1)));
    assert_eq!(held.previous().record, None);
    assert!(auth.observe(&LeaseScope::Project).record_present);
    match b.try_acquire(&mut || Ok(0)) {
        Err(LeaseState::HeldElsewhere { holder, epoch, .. }) => {
            assert_eq!((holder.as_str(), epoch), ("a", 1));
        }
        other => panic!("{other:?}"),
    }
    let refused = b.takeover(false, &mut || Ok(0)).unwrap_err();
    assert_eq!(refused.details["reason"], "HELD", "{refused:?}");
    let fence = held.fence();
    assert!(fence.is(&*held));
    assert!(held.release());
    assert!(fence.check().is_err() && fence.quick_check().is_err());
    let next = b.try_acquire(&mut || Ok(5)).unwrap();
    assert_eq!(next.epoch(), 6, "above the floor");
    assert_eq!(next.previous().record.as_deref(), Some("a"));
    assert!(!fence.is(&*next));
}

/// A dropped owner releases nothing: others wait until its record goes stale on the
/// authority's clock, then take it. The old holder's checks refuse from then on.
#[test]
fn the_mem_authority_takes_a_stale_lease_after_its_clock_says_so() {
    let e = env();
    let auth = MemLeaseAuthority::new(e.clock.clone());
    let mut a = auth.contender(&LeaseScope::Project, &Holder::new("a"));
    let mut b = auth.contender(&LeaseScope::Project, &Holder::new("b"));
    let held = a.try_acquire(&mut || Ok(0)).unwrap();
    let fence = held.fence();
    e.clock
        .advance(MemLeaseAuthority::STALE_AFTER - Duration::from_secs(1));
    assert!(matches!(
        b.try_acquire(&mut || Ok(0)),
        Err(LeaseState::HeldElsewhere { .. })
    ));
    e.clock.advance(Duration::from_secs(2));
    let next = b.try_acquire(&mut || Ok(0)).unwrap();
    assert_eq!(next.epoch(), 2);
    let lost = held.check().unwrap_err();
    assert!(!lost.transient && lost.reason.contains("b"), "{lost:?}");
    assert!(fence.check().is_err());
    drop(held);
    assert!(fence.quick_check().is_err(), "the owner is gone");
}

/// A floor that cannot be read refuses the claim (`Lost`; a takeover's `UNAVAILABLE`), and
/// nothing is recorded.
#[test]
fn the_mem_authority_claims_nothing_on_a_floor_error() {
    let e = env();
    let auth = MemLeaseAuthority::new(e.clock.clone());
    let mut a = auth.contender(&LeaseScope::Project, &Holder::new("a"));
    let lost = || Err(fin_store::lease::LeaseLost::unsure("cannot list"));
    match a.try_acquire(&mut lost.clone()) {
        Err(LeaseState::Lost { reason, .. }) => assert!(reason.contains("cannot list")),
        other => panic!("{other:?}"),
    }
    let refused = a.takeover(true, &mut lost.clone()).unwrap_err();
    assert_eq!(refused.details["reason"], "UNAVAILABLE", "{refused:?}");
    assert!(!auth.observe(&LeaseScope::Project).record_present);
    assert_eq!(a.try_acquire(&mut || Ok(0)).unwrap().epoch(), 1);
}
