//! [`MemLeaseAuthority`]: a lease kept in memory (plan Task 8, the lease half). A test-only
//! second `LeaseAuthority`: one record per scope, changed only by compare-and-swap on its
//! epoch, with staleness judged on an injected clock.
//!
//! What it models, as the folder authority does: one holder at a time; every acquisition at
//! an epoch above both the last one and the caller's floor (asked right before the claim, an
//! error refusing it); a released lease taken at once; a dropped owner released nothing, so
//! others wait out [`MemLeaseAuthority::STALE_AFTER`]; a fence that refuses once its owner is
//! gone or the record moved on. A held lease beats on each full check (there is no heartbeat
//! thread). The shared fence pass (U2 stage 3 Task 4) is one "listing" and one "read" per held
//! record, counted, with a listing that can be made to fail once and reads that can be made to
//! fail; a fence trusts a pass that covered it within its `max_age`, and otherwise runs one over
//! every lease this authority holds (a fresh check, over its own lease only). A failed read
//! withdraws that lease's trust only; a lease no pass read held for
//! [`MemLeaseAuthority::SELF_FENCE`] (from its acquisition) is lost alone. What it does not model: storage kinds (no takeover confirmation, no
//! `CONFIRM_REQUIRED`/`STALE_UNCONFIRMED`/`CONTENDED`), claim files (`Previous::claims` stays
//! empty), damaged records, self-fencing, the server-data lock.

use std::any::Any;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use fin_core::CoreError;
use fin_store::lease::authority::{
    FencePass, FenceVerdict, HeldLease, Holder, LeaseAuthority, LeaseContender, LeaseFence,
    LeaseScope, Observed,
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
    records: Mutex<HashMap<LeaseScope, Record>>,
    pass: Mutex<Passes>,
}

/// The shared fence pass's state: counters, scripted failures, trust and the leases held.
#[derive(Debug, Default)]
struct Passes {
    listings: u64,
    reads: u64,
    fail_listing: bool,
    /// Reads of each scope's record still to fail.
    fail_reads: HashMap<LeaseScope, u32>,
    /// When a pass last found each held lease held.
    trust: HashMap<(LeaseScope, u64), Instant>,
    /// When a pass last read each held lease held, or its acquisition (the per-lease bound).
    seen: HashMap<(LeaseScope, u64), Instant>,
    /// Leases lost by the bound, and why.
    lost: HashMap<(LeaseScope, u64), String>,
    /// Every lease handed out, while its owner lives.
    held: Vec<(LeaseScope, u64, Weak<AtomicBool>)>,
}

/// A lease authority in memory (module docs). Clones share the record.
#[derive(Debug, Clone)]
pub struct MemLeaseAuthority(Arc<Shared>);

impl MemLeaseAuthority {
    /// A record not beaten for this long is stale (the folder authority's local figure).
    pub const STALE_AFTER: Duration = Duration::from_secs(45);
    /// A held lease no pass read held for this long is lost (the folder's local 2×TTL).
    pub const SELF_FENCE: Duration = Duration::from_secs(20);

    pub fn new(clock: Arc<dyn MonoClock>) -> MemLeaseAuthority {
        MemLeaseAuthority(Arc::new(Shared {
            clock,
            records: Mutex::default(),
            pass: Mutex::default(),
        }))
    }

    /// Listings the shared pass made so far.
    pub fn listings(&self) -> u64 {
        self.0.pass.lock().unwrap().listings
    }

    /// Record reads the shared pass made so far.
    pub fn reads(&self) -> u64 {
        self.0.pass.lock().unwrap().reads
    }

    /// The next pass's listing fails.
    pub fn fail_next_listing(&self) {
        self.0.pass.lock().unwrap().fail_listing = true;
    }

    /// The next pass's read of `scope`'s record fails.
    pub fn fail_next_read(&self, scope: &LeaseScope) {
        self.fail_reads(scope, 1);
    }

    /// The next `n` reads of `scope`'s record fail (0: none).
    pub fn fail_reads(&self, scope: &LeaseScope, n: u32) {
        self.0
            .pass
            .lock()
            .unwrap()
            .fail_reads
            .insert(scope.clone(), n);
    }
}

impl LeaseAuthority for MemLeaseAuthority {
    fn contender(&self, scope: &LeaseScope, who: &Holder) -> Box<dyn LeaseContender> {
        Box::new(MemContender {
            shared: self.0.clone(),
            scope: scope.clone(),
            who: who.server_id.clone(),
        })
    }

    fn observe(&self, scope: &LeaseScope) -> Observed {
        Observed {
            record_present: self.0.records.lock().unwrap().contains_key(scope),
        }
    }

    fn fence_pass(&self, held: &[(LeaseScope, u64)]) -> FencePass {
        self.0.fence_pass(held)
    }
}

impl Shared {
    /// One pass (module docs): one listing, one read per lease; trust follows the verdicts.
    fn fence_pass(&self, held: &[(LeaseScope, u64)]) -> FencePass {
        let now = self.clock.now();
        let mut p = self.pass.lock().unwrap();
        p.listings += 1;
        let server_ms = Some(self.clock.server_shift_ms());
        if std::mem::take(&mut p.fail_listing) {
            let why = "LEASE_CHECK: the listing failed".to_string();
            for k in held {
                p.trust.remove(k);
            }
            return FencePass {
                verdicts: held
                    .iter()
                    .map(|(s, e)| (s.clone(), *e, FenceVerdict::Unsure(why.clone())))
                    .collect(),
                server_ms,
                check_error: Some(why),
            };
        }
        let records = self.records.lock().unwrap();
        let mut verdicts = Vec::new();
        for (scope, epoch) in held {
            p.reads += 1;
            let key = (scope.clone(), *epoch);
            let failing = p.fail_reads.get_mut(scope).filter(|n| **n > 0);
            let v = if let Some(n) = failing {
                *n -= 1;
                let unseen = p
                    .seen
                    .get(&key)
                    .is_some_and(|t| now >= *t + MemLeaseAuthority::SELF_FENCE);
                if unseen || p.lost.contains_key(&key) {
                    let why = "no pass read the record held for 2×TTL".to_string();
                    p.lost.entry(key.clone()).or_insert_with(|| why.clone());
                    FenceVerdict::Lost(why)
                } else {
                    FenceVerdict::Unsure("the read failed".to_string())
                }
            } else if let Some(why) = p.lost.get(&key) {
                FenceVerdict::Lost(why.clone())
            } else {
                match records.get(scope) {
                    Some(r) if r.epoch == *epoch && !r.released => FenceVerdict::Held,
                    Some(r) => FenceVerdict::Lost(format!("{} holds it at {}", r.holder, r.epoch)),
                    None => FenceVerdict::Lost("the record is gone".to_string()),
                }
            };
            match v {
                FenceVerdict::Held => {
                    p.seen.insert(key.clone(), now);
                    p.trust.insert(key, now)
                }
                _ => p.trust.remove(&key),
            };
            verdicts.push((scope.clone(), *epoch, v));
        }
        FencePass {
            verdicts,
            server_ms,
            check_error: None,
        }
    }

    /// The fence of `(scope, epoch)`: a pass that covered it up to `max_age` old is trusted,
    /// else one pass runs over every lease held (`None`: never trusted, and one pass over this
    /// lease alone).
    fn fenced(&self, scope: &LeaseScope, epoch: u64, max_age: Option<Duration>) -> FenceVerdict {
        let key = (scope.clone(), epoch);
        let held: Vec<(LeaseScope, u64)> = {
            let mut p = self.pass.lock().unwrap();
            let now = self.clock.now();
            let fresh = |t: &Instant| now.saturating_duration_since(*t) <= max_age.unwrap();
            if max_age.is_some() && p.trust.get(&key).is_some_and(fresh) {
                return FenceVerdict::Held;
            }
            p.held
                .retain(|(_, _, o)| o.upgrade().is_some_and(|o| o.load(SeqCst)));
            let mut held: Vec<_> = match max_age {
                Some(_) => p.held.iter().map(|(s, e, _)| (s.clone(), *e)).collect(),
                None => Vec::new(),
            };
            if !held.contains(&key) {
                held.push(key.clone());
            }
            held
        };
        let pass = self.fence_pass(&held);
        pass.verdict(scope, epoch).cloned().unwrap_or_else(|| {
            FenceVerdict::Unsure("the fence pass did not cover the lease".to_string())
        })
    }
}

struct MemContender {
    shared: Arc<Shared>,
    scope: LeaseScope,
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
            let seen = self
                .shared
                .records
                .lock()
                .unwrap()
                .get(&self.scope)
                .cloned();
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
            let mut records = self.shared.records.lock().unwrap();
            if records.get(&self.scope).map(|r| (r.epoch, r.released))
                != seen.as_ref().map(|r| (r.epoch, r.released))
            {
                continue;
            }
            let epoch = last.max(floor) + 1;
            let record = Record {
                epoch,
                holder: self.who.clone(),
                released: false,
                beat: self.shared.clock.now(),
            };
            records.insert(self.scope.clone(), record);
            drop(records);
            let owner = Arc::new(AtomicBool::new(true));
            let mut p = self.shared.pass.lock().unwrap();
            p.held
                .push((self.scope.clone(), epoch, Arc::downgrade(&owner)));
            p.seen
                .insert((self.scope.clone(), epoch), self.shared.clock.now());
            drop(p);
            return Ok(Box::new(MemHeld {
                shared: self.shared.clone(),
                scope: self.scope.clone(),
                epoch,
                who: self.who.clone(),
                owner,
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
            Refused::Floor(l) => LeaseState::from(l),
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
    scope: LeaseScope,
    epoch: u64,
    who: String,
    owner: Arc<AtomicBool>,
    previous: Previous,
}

fn lost(reason: impl Into<String>) -> LeaseLost {
    LeaseLost::lost(fin_store::lease::LostKind::Evidence, reason)
}

/// The check every handle makes: the owner is there and the record is still this lease;
/// `beat` refreshes its stamp.
fn checked(
    shared: &Shared,
    scope: &LeaseScope,
    owner: &AtomicBool,
    epoch: u64,
    beat: bool,
) -> Result<u64, LeaseLost> {
    if !owner.load(SeqCst) {
        return Err(LeaseLost::lost(
            fin_store::lease::LostKind::LetGo,
            "this server let the lease go",
        ));
    }
    if let Some(why) = shared
        .pass
        .lock()
        .unwrap()
        .lost
        .get(&(scope.clone(), epoch))
    {
        return Err(LeaseLost::lost(
            fin_store::lease::LostKind::Bound,
            why.clone(),
        ));
    }
    let mut records = shared.records.lock().unwrap();
    match records.get_mut(scope) {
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

    /// A pass of its own (over every lease held), then the in-memory check, which beats.
    fn check(&self) -> Result<u64, LeaseLost> {
        self.passed(None)?;
        checked(&self.shared, &self.scope, &self.owner, self.epoch, true)
    }

    fn quick_check(&self) -> Result<u64, LeaseLost> {
        checked(&self.shared, &self.scope, &self.owner, self.epoch, false)
    }

    fn check_recent(&self, max_age: Duration) -> Result<u64, LeaseLost> {
        self.passed(Some(max_age))?;
        self.quick_check()
    }

    fn state(&self) -> LeaseState {
        match self.quick_check() {
            Ok(epoch) => LeaseState::Held { epoch },
            Err(l) => LeaseState::from(l),
        }
    }

    fn previous(&self) -> &Previous {
        &self.previous
    }

    fn release(self: Box<Self>) -> bool {
        let mut records = self.shared.records.lock().unwrap();
        let ours = self.owner.load(SeqCst);
        match records.get_mut(&self.scope) {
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
            scope: self.scope.clone(),
            epoch: self.epoch,
            owner: self.owner.clone(),
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl MemHeld {
    /// The shared pass's verdict on this lease (trusted up to `max_age` old): a failed pass is a
    /// transient refusal.
    fn passed(&self, max_age: Option<Duration>) -> Result<(), LeaseLost> {
        match self.shared.fenced(&self.scope, self.epoch, max_age) {
            FenceVerdict::Held => Ok(()),
            // Only the bound fills `lost` (as the folder authority's evictions by it).
            FenceVerdict::Lost(why) => {
                let key = (self.scope.clone(), self.epoch);
                let bound = self.shared.pass.lock().unwrap().lost.contains_key(&key);
                let kind = if bound {
                    fin_store::lease::LostKind::Bound
                } else {
                    fin_store::lease::LostKind::Evidence
                };
                Err(LeaseLost::lost(kind, why))
            }
            FenceVerdict::Unsure(reason) => Err(LeaseLost::unsure(reason)),
        }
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
    scope: LeaseScope,
    epoch: u64,
    owner: Arc<AtomicBool>,
}

impl LeaseFence for MemFence {
    fn check(&self) -> Result<u64, LeaseLost> {
        checked(&self.shared, &self.scope, &self.owner, self.epoch, false)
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
