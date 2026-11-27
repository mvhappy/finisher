//! The ordering rule's gate per branch (spec 4 §4.9.3 "The ordering rule is per branch"; U2
//! stage 3 Task 7, D2 (a)): when a branch's block may lift outside the tick
//! ([`Store::lift`]), and what a write it blocks is refused with ([`Store::gate_refusal`]).
//!
//! A block lifts at the first clean import pass that started at or after its acquisition and,
//! when the directory-cache wait applies, at or after that wait (`super` module docs). The
//! tick's full pass lifts every block it may (`Store::after_pass`). Outside the tick, an
//! acquisition (a write's set, a sweep, a project-file write, a compaction run's start, the
//! test hook) lifts the blocks of the branches it named whose wait is over: a tick pass that
//! started after them and is still running is used instead (no second pass), else one inline
//! pass for all of them (`crate::import::filtered`). A brand-new branch of this device has no
//! block (nothing can exist under a fresh id).

use std::time::{Duration, Instant};

use fin_core::CoreError;
use serde_json::json;

use super::in_id_order;
use crate::import::ReadOnlyReason;
use crate::{Store, StoreError};

/// The `retryAfterMs` of a block whose wait is over while a tick pass reads the folder: one
/// that may lift it, or any (the inline pass waits for it: it would read without the
/// scanner's cache, which that pass holds).
pub(crate) const RUNNING_PASS_RETRY: Duration = Duration::from_millis(250);

impl Store {
    /// Lifts the blocks of `branches` (held, their wait over) as the module docs say. Each
    /// asks at most once per call. Serialised with the tick's pass: while one reads, no inline
    /// pass runs (the write is refused with [`RUNNING_PASS_RETRY`]). An inline pass that
    /// fails (a busy or failing database) lifts nothing: a refusal, never a lost lease.
    pub(crate) fn lift(&mut self, branches: &[String]) -> Result<(), StoreError> {
        let now = self.ctl.now();
        let due: Vec<String> = in_id_order(branches)
            .into_iter()
            .filter(|b| self.holds(b))
            .filter(|b| self.ctl.gate_of(b).is_some_and(|p| p.waited(now)))
            .collect();
        if due.is_empty() || self.phase.tick_reading() {
            return Ok(());
        }
        for b in self.inline_pass(&due).unwrap_or_default() {
            self.ctl.open_gate(&b);
        }
        Ok(())
    }

    /// Each of `branches` is blocked as in `gate` (a snapshot from before a refused write or
    /// run that took them), where it is still held; open elsewhere.
    pub(crate) fn restore_gates(&mut self, branches: &[String], gate: &super::Gate) {
        let leases = &self.export.leases;
        self.ctl.restore_gates(branches, gate, |b| leases.holds(b));
    }

    /// How long a write blocked on `branch` should wait before it tries again, at `now`: the
    /// rest of the directory-cache wait, else (a pass still to run or running) the next poll.
    fn retry_after(&self, branch: &str, now: Instant) -> Duration {
        match self.ctl.gate_of(branch) {
            Some(p) if !p.waited(now) => p.wait_until.unwrap_or(now).saturating_duration_since(now),
            Some(_) if self.phase.tick_reading() => RUNNING_PASS_RETRY,
            _ => super::poll_every(self.storage_kind()),
        }
    }

    /// `PROJECT_READ_ONLY`, reason `CATCHING_UP`, for a write to `branches` while the ordering
    /// rule blocks any of them (held ones only): `details {branch, retryAfterMs}`, or
    /// `{branches, retryAfterMs}` (id order, the largest wait) for several. A blocked branch
    /// that also rests on a differing seed (#578) adds that cause (`seedBranch`, and
    /// `seedRebuildFailed` once its rebuild failed): one refusal, both causes.
    pub(crate) fn gate_refusal<'a>(
        &self,
        branches: impl IntoIterator<Item = &'a String>,
    ) -> Option<CoreError> {
        let now = self.ctl.now();
        let blocked: Vec<String> = in_id_order(branches)
            .into_iter()
            .filter(|b| self.holds(b) && self.ctl.gated(b))
            .collect();
        let wait = blocked.iter().map(|b| self.retry_after(b, now)).max()?;
        let reason = ReadOnlyReason::CatchingUp;
        let mut e = crate::import::read_only_core(&self.project_id, reason);
        let ms = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX).max(1);
        e.message = match blocked.as_slice() {
            [b] => {
                e.details["branch"] = json!(b);
                format!(
                    "branch {b} is read-only ({}): this server has just acquired its lease and has not caught up with the folder yet",
                    reason.code()
                )
            }
            _ => {
                e.details["branches"] = json!(blocked);
                format!(
                    "branches {} are read-only ({}): this server has just acquired their leases and has not caught up with the folder yet",
                    blocked.join(", "),
                    reason.code()
                )
            }
        };
        e.details["retryAfterMs"] = json!(ms);
        if let Some((seed, failed)) = blocked.iter().find_map(|b| self.seed_of(b)) {
            e.details["seedBranch"] = json!(seed);
            if let Some(code) = failed {
                e.details["seedRebuildFailed"] = json!(code);
            }
        }
        Some(e)
    }

    /// The branch whose differing seed `branch` rests on (#578), and the failed rebuild's code.
    pub(crate) fn seed_of(&self, branch: &str) -> Option<(String, Option<String>)> {
        let seed = crate::diffs::catching_up(&self.conn, branch)
            .ok()
            .flatten()?;
        let failed = crate::db::meta(&self.conn, crate::diffs::SEED_REBUILD_FAILED)
            .ok()
            .flatten();
        Some((seed, failed))
    }

    /// Whether this server holds `branch` and the ordering rule does not block it: a
    /// maintenance step (compaction's) may write and delete under its lease (spec 4 §4.9.3).
    pub(crate) fn caught_up(&self, branch: &str) -> bool {
        self.holds(branch) && !self.ctl.gated(branch)
    }
}
