//! The lease's part of read-only and of the status (spec 4 §4.9.3 "Read-only becomes per
//! branch", "Refusals", "Status"; U2 stage 3 Task 8).
//!
//! The lease reasons (`LEASE_HELD`, `LEASE_LOST`, `CATCHING_UP`) are a branch's: each branch
//! answers its own ([`Store::lease_read_only_of`]), under the project's reason, its subtree's
//! and `REMOTE_OWNER` (`Store::read_only_for`), and `branches[].readOnly` shows it (scope: the
//! branch itself). `Store::read_only`, the project's reason, carries none.
//!
//! `CATCHING_UP` is a branch's own too: the ordering rule's block after its acquisition (the
//! gate per branch, Task 7), else a differing seed it rests on (#578, the write path's
//! refusal), reported alike by `read_only_for(b)`, `branches[].readOnly` and the write path.
//!
//! *On the wire* (Task 12): `status.leases` and `status.beat` (and `status.relays` while a
//! relay is held) are [`Store::lease_states`], and `status.readOnly` is the project's reason
//! alone. [`Store::main_read_only`] (the project's, else `main`'s lease reason) stays for the
//! work this server does for the project under `main`'s lease, and for fin-node's journal.

use std::collections::BTreeMap;

use fin_core::CoreError;
use fin_core::branch::MAIN;
use serde::{Deserialize, Serialize};

use super::ProjectStatus;
use crate::Store;
use crate::import::ReadOnlyReason;
use crate::lease::{LeaseState, LostKind};

/// Every branch lease this server holds or has seen held elsewhere, and its beat
/// ([`Store::lease_states`]; spec 4 §4.9.3 "Status": `leases` and `beat`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaseStates {
    /// By branch id: `main` always; every other branch held here, held or stale elsewhere as
    /// last seen, or lost (by evidence, the self-fence, an unreachable folder). A branch never
    /// taken, or let go by this server, is not listed.
    pub leases: BTreeMap<String, LeaseState>,
    /// By branch id: the device each lease held here as a relay is held for (`relayFor`, spec
    /// 4 §4.9.4). Empty unless a relay is held.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub relays: BTreeMap<String, String>,
    pub beat: BeatState,
}

/// This server's beat in the project (`beat` in spec 4 §4.9.3 "Status").
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BeatState {
    /// Milliseconds since this server's last beat that passed (or the acquisition that started
    /// its beat), by the lease's clock; `None` while it holds nothing.
    pub age_server_ms: Option<i64>,
    /// The last fencing check failed only because `.finisher/` could not be listed (the leases
    /// stand).
    pub check: Option<String>,
}

impl LeaseStates {
    /// The states without what changes at every beat (the beat's age, another holder's age):
    /// a change of this is a status change, a beat alone is not.
    pub fn without_ages(&self) -> LeaseStates {
        let mut s = self.clone();
        s.beat.age_server_ms = None;
        for l in s.leases.values_mut() {
            clear_age(l);
        }
        s
    }
}

fn clear_age(l: &mut LeaseState) {
    if let LeaseState::HeldElsewhere { age_server_ms, .. } = l {
        *age_server_ms = None;
    }
}

/// Whether `state`, of a branch not held here, is a reason of its own: held or stale
/// elsewhere, or lost. Never taken, or let go by this server: none (the next write takes it).
fn has_reason(state: &LeaseState) -> bool {
    !matches!(
        state,
        LeaseState::Held { .. }
            | LeaseState::Lost {
                kind: LostKind::NotTaken | LostKind::Released | LostKind::IdleReleased,
                ..
            }
    )
}

impl Store {
    /// The project's reason, else `main`'s lease reason (no `REMOTE_OWNER`: the project's own
    /// files are no branch's log): what gates the work this server does for the project under
    /// `main`'s lease (a project-file write, a compaction run, a restore, the sweep's doubts),
    /// as `Store::read_only` did before stage 3, and what fin-node's journal records as
    /// `storage.state`. `status.readOnly` is the project's reason alone (Task 12).
    pub fn main_read_only(&self) -> Option<ReadOnlyReason> {
        self.read_only().or_else(|| self.lease_read_only_of(MAIN))
    }

    /// `branch`'s lease reason (spec 4 §4.9.3). Held: `CATCHING_UP` while the ordering rule
    /// blocks it. Not held: what its last attempt or look found (`LEASE_HELD` held or stale
    /// elsewhere; `LEASE_LOST` lost by evidence, the self-fence, an unreachable folder); not
    /// taken or let go, none (the next write takes it).
    pub(crate) fn lease_read_only_of(&self, branch: &str) -> Option<ReadOnlyReason> {
        if self.holds(branch) {
            return self.gate_read_only_of(branch);
        }
        match self.lease_state_of(branch) {
            LeaseState::HeldElsewhere { .. } | LeaseState::Stale { .. } => {
                Some(ReadOnlyReason::LeaseHeld)
            }
            s if has_reason(&s) => Some(ReadOnlyReason::LeaseLost),
            _ => None,
        }
    }

    /// What a write on `branch` meets after its subtree and `REMOTE_OWNER`: its lease reason,
    /// else `CATCHING_UP` while it rests on a differing seed (#578; the write path's order,
    /// lease before seed). `read_only_for(b)` and `branches[].readOnly` show it; the work done
    /// for the project under `main`'s lease ([`Store::main_read_only`]) looks at the lease's
    /// alone, as before.
    pub(crate) fn branch_write_reason(&self, branch: &str) -> Option<ReadOnlyReason> {
        self.lease_read_only_of(branch)
            .or_else(|| self.seed_of(branch).map(|_| ReadOnlyReason::CatchingUp))
    }

    /// `PROJECT_READ_ONLY` for a write on `branch` refused by its lease reason, if it has one:
    /// `LEASE_HELD` `{branch, holder}`, `LEASE_LOST` `{branch, cause}`, `CATCHING_UP`
    /// `{branch, retryAfterMs}` as the write path refuses it (`Store::gate_refusal`, with the
    /// seed's `seedBranch` when both hold).
    pub(crate) fn lease_refusal_of(&self, branch: &str) -> Option<CoreError> {
        match self.lease_read_only_of(branch)? {
            ReadOnlyReason::CatchingUp => self.gate_refusal(std::iter::once(&branch.to_string())),
            _ => {
                let state = self.lease_state_of(branch);
                Some(crate::write::lease_refusal(
                    &self.project_id,
                    branch,
                    &state,
                ))
            }
        }
    }

    /// `CATCHING_UP` while the ordering rule blocks `branch` after its acquisition (the gate
    /// per branch, Task 7).
    pub(crate) fn gate_read_only_of(&self, branch: &str) -> Option<ReadOnlyReason> {
        self.ctl.gated(branch).then_some(ReadOnlyReason::CatchingUp)
    }

    /// The device `branch`'s lease is held here for as a relay, as its record names it
    /// (`relayFor`, spec 4 §4.9.4: set at the acquisition, `crate::tick::relay`); `None` when
    /// not held or no relay. In memory.
    pub fn lease_relay_for(&self, branch: &str) -> Option<String> {
        let id = self.branch_or_raw(branch);
        if !self.holds(&id) {
            return None;
        }
        self.export.leases.get(&id)?.relay_for().map(str::to_string)
    }

    /// Every branch lease this server holds or has seen held elsewhere (or lost), `main`
    /// always, and the beat's age and last check ([`LeaseStates`]). In memory: no folder I/O.
    pub fn lease_states(&self) -> LeaseStates {
        let mut leases = BTreeMap::new();
        leases.insert(MAIN.to_string(), self.lease_state_of(MAIN));
        let held = self.export.leases.branches();
        for b in held.iter().cloned().chain(self.ctl.noted_branches()) {
            let state = self.lease_state_of(&b);
            if self.holds(&b) || has_reason(&state) {
                leases.insert(b, state);
            }
        }
        let age = held
            .iter()
            .filter(|b| self.holds(b))
            .find_map(|b| self.lease_of(b)?.scheduler().since_beat())
            .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        let relays = held
            .iter()
            .filter(|b| self.holds(b))
            .filter_map(|b| {
                Some((
                    b.clone(),
                    self.export.leases.get(b)?.relay_for()?.to_string(),
                ))
            })
            .collect();
        LeaseStates {
            leases,
            relays,
            beat: BeatState {
                age_server_ms: age,
                check: self.ctl.check_error.clone(),
            },
        }
    }
}

/// `status` without what changes on every poll or beat (another holder's age, the beat's).
pub(super) fn stable(s: &ProjectStatus) -> ProjectStatus {
    let mut s = s.clone();
    s.leases.values_mut().for_each(clear_age);
    s.beat.age_server_ms = None;
    s
}
