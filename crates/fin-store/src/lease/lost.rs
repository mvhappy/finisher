//! [`LostKind`]: why a lease is lost (or a fence refused), typed, beside the human reason, so a
//! store can act on it without parsing text: a branch lease released for being idle is
//! re-acquired on demand at the next write (U2 stage 3 Tasks 6 and 8), one lost to evidence is
//! not.

use super::{LeaseLost, LeaseState};

/// Why a lease is lost, or a fence refused ([`LeaseLost::kind`], [`LeaseState::Lost`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum LostKind {
    /// Its holder released it (a clean close, `release`).
    Released,
    /// The store has not taken it since its open (or it went with nothing to say why): leases
    /// are acquired on demand (spec 4 §4.9.3), so the next write to the branch takes it.
    NotTaken,
    /// A branch lease its table released after the branch's idle window (spec 4 §4.9.3 "Idle
    /// release"): nothing else holds the branch because of it; the next write may take it again.
    IdleReleased,
    /// A fence (a check, a beat, a fence pass) found the record another server's or missing, or
    /// a young claim above its epoch; or a takeover found right after its own release write.
    Evidence,
    /// A branch lease no fence pass read held for 2×TTL (the per-branch bound).
    Bound,
    /// No successful heartbeat (or beat of its table) for 2×TTL: the self-fence.
    SelfFenced,
    /// Another process runs as this server (`SERVER_ID_SHARED`).
    Twin,
    /// This server let it go (dropped or released): a fence held past its owner refuses.
    LetGo,
    /// Only this check failed (the folder could not be listed or the record read): the write is
    /// refused, the lease stands ([`LeaseLost::transient`]).
    Unsure,
    /// Not held for another reason: it could not be acquired or kept (the folder unreachable, a
    /// thread that could not start or panicked, the store holding none).
    #[default]
    Unavailable,
}

impl LeaseLost {
    /// The lease is lost for `kind` (not transient).
    pub fn lost(kind: LostKind, reason: impl Into<String>) -> LeaseLost {
        LeaseLost {
            reason: reason.into(),
            transient: false,
            kind,
        }
    }

    /// Only this check failed ([`LostKind::Unsure`], transient).
    pub fn unsure(reason: impl Into<String>) -> LeaseLost {
        LeaseLost {
            reason: reason.into(),
            transient: true,
            kind: LostKind::Unsure,
        }
    }
}

impl LeaseState {
    /// [`LeaseState::Lost`] for `kind`.
    pub fn lost(kind: LostKind, reason: impl Into<String>) -> LeaseState {
        LeaseState::Lost {
            reason: reason.into(),
            kind,
        }
    }

    /// Why the lease is lost, if it is.
    pub fn lost_kind(&self) -> Option<LostKind> {
        match self {
            LeaseState::Lost { kind, .. } => Some(*kind),
            _ => None,
        }
    }
}

impl From<LeaseLost> for LeaseState {
    fn from(l: LeaseLost) -> LeaseState {
        LeaseState::Lost {
            reason: l.reason,
            kind: l.kind,
        }
    }
}
