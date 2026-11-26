//! [`MemLeaseAuthority`]: a lease kept in memory (plan Task 8, the lease half). A test-only
//! second `LeaseAuthority`: one record per authority, changed only by compare-and-swap on its
//! epoch, with staleness judged on an injected clock.
//!
//! What it models, as the folder authority does: one holder at a time; every acquisition at
//! an epoch above both the last one and the caller's floor (asked right before the claim, an
//! error refusing it); a released lease taken at once; a dropped owner released nothing, so
//! others wait out [`MemLeaseAuthority::STALE_AFTER`]; a fence that refuses once its owner is
//! gone or the record moved on. A held lease beats on each full check (there is no heartbeat
//! thread). What it does not model: storage kinds (no takeover confirmation, no
//! `CONFIRM_REQUIRED`/`STALE_UNCONFIRMED`/`CONTENDED`), claim files (`Previous::claims` stays
//! empty), damaged records, self-fencing, the server-data lock.

use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fin_core::CoreError;
use fin_store::lease::authority::{
    HeldLease, Holder, LeaseAuthority, LeaseContender, LeaseFence, LeaseScope, Observed,
};
use fin_store::lease::{LeaseLost, LeaseState, MonoClock, Previous};

/// The one record: who holds which epoch, and when it last beat.
#[derive(Debug, Clone)]
struct Record {
    epoch: u64,
    holder: String,
    released: bool,
    beat: Instant,
}

#[derive(Debug)]
struct Shared {
    clock: Arc<dyn MonoClock>,
    record: Mutex<Option<Record>>,
}

/// A lease authority in memory (module docs). Clones share the record.
#[derive(Debug, Clone)]
pub struct MemLeaseAuthority(Arc<Shared>);

impl MemLeaseAuthority {
    /// A record not beaten for this long is stale (the folder authority's local figure).
    pub const STALE_AFTER: Duration = Duration::from_secs(45);

    pub fn new(clock: Arc<dyn MonoClock>) -> MemLeaseAuthority {
        MemLeaseAuthority(Arc::new(Shared {
            clock,
            record: Mutex::new(None),
        }))
    }
}

impl LeaseAuthority for MemLeaseAuthority {
    fn contender(&self, scope: &LeaseScope, who: &Holder) -> Box<dyn LeaseContender> {
        assert_eq!(*scope, LeaseScope::Project);
        Box::new(MemContender {
            shared: self.0.clone(),
            who: who.server_id.clone(),
        })
    }

    fn observe(&self, scope: &LeaseScope) -> Observed {
        assert_eq!(*scope, LeaseScope::Project);
        Observed {
            record_present: self.0.record.lock().unwrap().is_some(),
        }
    }
}

struct MemContender {
    shared: Arc<Shared>,
    who: String,
}

/// Why a claim did not happen.
enum Refused {
    Held { holder: String, epoch: u64 },
    Floor(LeaseLost),
}

impl MemContender {
    /// Claims the record unless another server holds it (`force`: whatever its state); the
    /// floor is asked outside the lock, and the claim is a compare-and-swap on the `(epoch, released)` it read (a beat between the read and the swap is not compared: these tests are single-threaded).
    fn claim(
        &self,
        force: bool,
        floor: &mut dyn FnMut() -> Result<u64, LeaseLost>,
    ) -> Result<Box<dyn HeldLease>, Refused> {
        loop {
            let seen = self.shared.record.lock().unwrap().clone();
            if let Some(r) = &seen {
                let live = !r.released
                    && self.shared.clock.now().saturating_duration_since(r.beat)
                        < MemLeaseAuthority::STALE_AFTER;
                if live && r.holder != self.who && !force {
                    return Err(Refused::Held {
                        holder: r.holder.clone(),
                        epoch: r.epoch,
                    });
                }
            }
            let floor = floor().map_err(Refused::Floor)?;
            let last = seen.as_ref().map_or(0, |r| r.epoch);
            let mut record = self.shared.record.lock().unwrap();
            if record.as_ref().map(|r| (r.epoch, r.released))
                != seen.as_ref().map(|r| (r.epoch, r.released))
            {
                continue;
            }
            let epoch = last.max(floor) + 1;
            *record = Some(Record {
                epoch,
                holder: self.who.clone(),
                released: false,
                beat: self.shared.clock.now(),
            });
            return Ok(Box::new(MemHeld {
                shared: self.shared.clone(),
                epoch,
                who: self.who.clone(),
                owner: Arc::new(AtomicBool::new(true)),
                previous: Previous {
                    record: seen.map(|r| r.holder),
                    ..Previous::default()
                },
            }));
        }
    }
}

fn takeover_refused(reason: &str, message: String) -> CoreError {
    CoreError::new("LEASE_TAKEOVER_REFUSED", message)
        .with_details(serde_json::json!({ "reason": reason }))
}

impl LeaseContender for MemContender {
    fn try_acquire(
        &mut self,
        floor: &mut dyn FnMut() -> Result<u64, LeaseLost>,
    ) -> Result<Box<dyn HeldLease>, LeaseState> {
        self.claim(false, floor).map_err(|r| match r {
            Refused::Held { holder, epoch } => LeaseState::HeldElsewhere {
                holder,
                epoch,
                age_server_ms: None,
            },
            Refused::Floor(l) => LeaseState::Lost { reason: l.reason },
        })
    }

    fn takeover(
        &mut self,
        confirm: bool,
        floor: &mut dyn FnMut() -> Result<u64, LeaseLost>,
    ) -> Result<Box<dyn HeldLease>, CoreError> {
        self.claim(confirm, floor).map_err(|r| match r {
            Refused::Held { holder, .. } => {
                takeover_refused("HELD", format!("{holder} holds the lease"))
            }
            Refused::Floor(l) => takeover_refused("UNAVAILABLE", l.reason),
        })
    }
}

/// A lease held at `epoch` by `who`; `owner` is false once it is dropped or released.
#[derive(Debug)]
struct MemHeld {
    shared: Arc<Shared>,
    epoch: u64,
    who: String,
    owner: Arc<AtomicBool>,
    previous: Previous,
}

fn lost(reason: impl Into<String>) -> LeaseLost {
    LeaseLost {
        reason: reason.into(),
        transient: false,
    }
}

/// The check every handle makes: the owner is there and the record is still this lease;
/// `beat` refreshes its stamp.
fn checked(shared: &Shared, owner: &AtomicBool, epoch: u64, beat: bool) -> Result<u64, LeaseLost> {
    if !owner.load(SeqCst) {
        return Err(lost("this server let the lease go"));
    }
    let mut record = shared.record.lock().unwrap();
    match record.as_mut() {
        Some(r) if r.epoch == epoch && !r.released => {
            if beat {
                r.beat = shared.clock.now();
            }
            Ok(epoch)
        }
        Some(r) => Err(lost(format!(
            "{} holds the lease at epoch {}",
            r.holder, r.epoch
        ))),
        None => Err(lost("the lease record is gone")),
    }
}

impl HeldLease for MemHeld {
    fn epoch(&self) -> u64 {
        self.epoch
    }

    fn check(&self) -> Result<u64, LeaseLost> {
        checked(&self.shared, &self.owner, self.epoch, true)
    }

    fn quick_check(&self) -> Result<u64, LeaseLost> {
        checked(&self.shared, &self.owner, self.epoch, false)
    }

    // `max_age` is ignored on purpose: the record is in memory, so a check is always fresh.
    fn check_recent(&self, _max_age: Duration) -> Result<u64, LeaseLost> {
        self.quick_check()
    }

    fn state(&self) -> LeaseState {
        match self.quick_check() {
            Ok(epoch) => LeaseState::Held { epoch },
            Err(l) => LeaseState::Lost { reason: l.reason },
        }
    }

    fn previous(&self) -> &Previous {
        &self.previous
    }

    fn release(self: Box<Self>) -> bool {
        let mut record = self.shared.record.lock().unwrap();
        let ours = self.owner.load(SeqCst);
        match record.as_mut() {
            Some(r) if ours && r.epoch == self.epoch && r.holder == self.who && !r.released => {
                r.released = true;
                true
            }
            _ => false,
        }
        // `self` drops here: the fence refuses from now on.
    }

    fn fence(&self) -> Arc<dyn LeaseFence> {
        Arc::new(MemFence {
            shared: self.shared.clone(),
            epoch: self.epoch,
            owner: self.owner.clone(),
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl Drop for MemHeld {
    fn drop(&mut self) {
        self.owner.store(false, SeqCst);
    }
}

/// A [`MemHeld`]'s fence: the same checks, with no beat.
struct MemFence {
    shared: Arc<Shared>,
    epoch: u64,
    owner: Arc<AtomicBool>,
}

impl LeaseFence for MemFence {
    fn check(&self) -> Result<u64, LeaseLost> {
        checked(&self.shared, &self.owner, self.epoch, false)
    }

    fn quick_check(&self) -> Result<u64, LeaseLost> {
        self.check()
    }

    fn is(&self, lease: &dyn HeldLease) -> bool {
        lease
            .as_any()
            .downcast_ref::<MemHeld>()
            .is_some_and(|l| Arc::ptr_eq(&l.owner, &self.owner))
    }
}
