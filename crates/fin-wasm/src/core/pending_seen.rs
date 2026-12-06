//! The seen-rev judgment of pending transactions (#599 item 2, arch D41; D50 plan Task 4, open
//! design point 5 and review fix (4)), for [`crate::core::pending`]:
//!
//! - **The stamp.** The embedder gives the author the server will stamp on the session's writes
//!   (from `auth.whoami`); without one (the default) nothing here runs and no `seenRev` is sent,
//!   as before D41 was switched on (#634).
//! - **What is sent.** With a stamp, each tx's send form carries `seenRev`, the committed rev it
//!   was proposed at, kept for its whole life (also once an earlier own edit resolving advanced
//!   the `baseRev` it is sent with), and `seenGeneration`, the session's generation, which the
//!   store requires with it (`fin_store` `CommitOpts::seen_generation`).
//! - **The judgment.** After each record (and each refusal, withdrawal or new measurer) every
//!   queued tx is judged as the store judges it sent now: its part of what is drawn, made at the
//!   head with the txs before it applied, over `(seenRev, head]` with those txs as records of
//!   its own author after the head (as they will be when it is sent), by the store's own
//!   function ([`judge_rewinding`]); records of the stamped author (the user's second device)
//!   are only followed. A refusal (`CONFLICT`: `MOVED_SINCE_SEEN`, `CHANGED_SINCE_SEEN`, …,
//!   with `details.seen` as the store adds it) drops the tx with what depends on it, and the
//!   rest are drawn and judged again.
//!   A window longer than [`SEEN_WINDOW_MAX`] records (`head - seenRev`, the txs before it
//!   counted) is `SEEN_TOO_OLD` before anything is judged, whoever wrote its records, as the
//!   store refuses it. A refused head is answered as the server's refusal of it sent now
//!   (`reject`: the frame moves to the head, the rest are rebased past its form inverted), not
//!   removed in the frame as a withdrawal is: there a later tx written over the head's effect
//!   can meet the records since the frame and be dropped, though the store commits it.
//! - **Copies.** The session cannot read a copy's origin, so no copy is the author's own here
//!   (`own_frames` with no `own_copies`, #760): when her own merge or cherry-pick lands while
//!   edits are queued, a tx may be dropped that the store, which finds her own copies, would
//!   commit. That is the safe side: it refuses more, never less.
//! - **Not judged:** anything while a sent tx is in flight (the judgment would count it
//!   committed, and a queued tx dropped on that premise would be lost if the server refuses it;
//!   the queue is judged once its record arrives or it is refused), a held queue (nothing is
//!   drawn), and a tx whose window is no longer held (more records than the prediction window
//!   since it was proposed, or proposed before the stamp was set) unless it is too old: it is
//!   sent as it is and the server decides.

use std::collections::{BTreeMap, BTreeSet};

use fin_core::rebase::{
    Conflict, Conflicts, SEEN_WINDOW_MAX, Window, judge_rewinding, own_frames, reasons,
};
use fin_core::{
    Applied, ApplyEnv, ApplyMode, CommittedTx, CoreError, Op, Project, TextMeasurer, Tx,
};
use serde_json::{Value, json};

use crate::core::pending::{Entry, Event, Pending};
use crate::core::pending_names::{ns, replace, strip_ops};
use crate::core::pending_rebase::apply_in;

/// The stamp and the records the pending txs' windows need.
#[derive(Debug, Default)]
pub(crate) struct Seen {
    /// The author the server stamps on the session's writes.
    stamp: Option<String>,
    /// Judgment off (tests: a twin that sends `seenRev` and lets the server decide).
    off: bool,
    /// The records after `from`, oldest first (during a judgment, the pending txs after them).
    log: Vec<CommittedTx>,
    /// The inverse of each record of `log`.
    inverses: Vec<Vec<Op>>,
    /// Every record above this rev is in `log`.
    from: u64,
}

/// `e` (a `CONFLICT` of `tx`, judged with the head at `head`, where the store has it when `tx`
/// is sent: the txs before it committed, and its `baseRev` there) with `details.seen`, as the
/// store adds it.
fn with_seen(mut e: CoreError, tx: &Tx, head: u64) -> CoreError {
    if let Value::Object(map) = &mut e.details {
        let seen = json!({
            "seenRev": tx.seen_rev,
            "baseRev": head,
            "head": head,
            "branch": tx.branch,
        });
        map.insert("seen".into(), seen);
    }
    e
}

/// Whether the window of `e`, sent with the head at `head`, is longer than the store judges.
fn too_old(e: &Entry, head: u64) -> bool {
    head.saturating_sub(e.proposed_rev) > SEEN_WINDOW_MAX as u64
}

/// The store's refusal of a window too long to judge, for `tx` sent with the head at `head`.
fn too_old_error(tx: &Tx, head: u64) -> CoreError {
    let c = Conflicts::one(Conflict::new(&tx.tx_id, 0, reasons::SEEN_TOO_OLD, None));
    with_seen(c.into(), tx, head)
}

impl Pending {
    /// The author the server stamps on this session's writes (`None`: unstamped, no judgment and
    /// no `seenRev`), from the committed rev `rev` on.
    pub fn set_stamp(&mut self, stamp: Option<String>, rev: u64) {
        self.seen.stamp = stamp.filter(|s| !s.is_empty());
        self.seen.log.clear();
        self.seen.inverses.clear();
        self.seen.from = rev;
    }

    /// Whether the judgment runs (it does unless turned off); for tests.
    pub fn set_judging(&mut self, on: bool) {
        self.seen.off = !on;
    }

    /// The `seenRev` a send form of `e` carries: its proposing rev, when stamped.
    pub(super) fn seen_rev(&self, e: &Entry) -> Option<u64> {
        self.seen.stamp.as_ref().map(|_| e.proposed_rev)
    }

    /// Keeps record `c` and its `inverse` for the windows of the pending txs.
    pub(crate) fn log_seen(&mut self, c: &CommittedTx, inverse: &[Op]) {
        if self.seen.stamp.is_none() {
            return;
        }
        self.seen.log.push(c.clone());
        self.seen.inverses.push(inverse.to_vec());
        self.trim_seen();
    }

    /// Drops the records no pending tx's window needs, and those past the prediction window or
    /// [`SEEN_WINDOW_MAX`] (a window that needs them is too old to judge).
    pub(crate) fn trim_seen(&mut self) {
        let floor = self.entries.iter().map(|e| e.proposed_rev).min();
        let log = &self.seen.log;
        let unneeded = log.partition_point(|c| floor.is_none_or(|f| c.rev <= f));
        let past = log.len().saturating_sub(self.window.min(SEEN_WINDOW_MAX));
        let k = unneeded.max(past);
        if k > 0 {
            self.seen.from = self.seen.from.max(log[k - 1].rev);
            self.seen.log.drain(..k);
            self.seen.inverses.drain(..k);
        }
    }

    /// Judges the queue (module docs) and drops what the server would refuse; `rebased` events
    /// since `from` are kept once per tx still pending.
    pub(crate) fn judge_seen(
        &mut self,
        committed: &Project,
        rev: u64,
        m: Option<&dyn TextMeasurer>,
        from: usize,
    ) {
        let mut dropped = false;
        while let Some((i, error)) = self.first_refused(committed, rev, m) {
            if i == 0 {
                // As the server's refusal of it sent now is answered (`mark_sent`, `reject`):
                // the frame moves to the head, the rest are rebased past its form inverted
                // (not `remove`, module docs; `judged_head_drop_keeps_what_the_store_commits`).
                self.write_over_head(committed, rev);
                let (tx_id, ord) = (self.entries[0].tx_id.clone(), self.entries[0].ord);
                self.events.push(Event::Dropped {
                    tx_id,
                    error,
                    because: None,
                });
                self.drop_dependants(0);
                self.offer(ord, true);
                self.replace_head(committed, rev, None);
            } else {
                self.remove(i, Some((error, None)));
            }
            self.predict(committed, rev, m, i);
            dropped = true;
        }
        self.trim_seen();
        if !dropped {
            return;
        }
        let tail = self.events.split_off(from.min(self.events.len()));
        let mut once = BTreeSet::new();
        for ev in tail {
            if let Event::Rebased { tx_id } = &ev
                && (self.find(tx_id).is_none() || !once.insert(tx_id.clone()))
            {
                continue;
            }
            self.events.push(ev);
        }
    }

    /// The first queued tx the server would refuse, with the refusal.
    fn first_refused(
        &mut self,
        committed: &Project,
        rev: u64,
        m: Option<&dyn TextMeasurer>,
    ) -> Option<(usize, CoreError)> {
        let stamp = self.seen.stamp.clone().filter(|_| !self.seen.off)?;
        // In flight, the sent tx would be judged committed (module docs): wait for its answer.
        if self.entries.first()?.frozen.is_some() {
            return None;
        }
        let from = self.seen.from;
        let floor = self
            .entries
            .iter()
            .map(|e| e.proposed_rev)
            .filter(|&p| p >= from)
            .min();
        // A record the judge compares in some window: another author's, or one of hers it
        // compares as his (a copy, none her own here, or an undo above his: `own_frames`,
        // #746, #760).
        let foreign = floor.is_some_and(|f| {
            let start = self.seen.log.partition_point(|c| c.rev <= f);
            let window: Vec<&CommittedTx> = self.seen.log[start..].iter().collect();
            own_frames(&stamp, &window, &[]).contains(&false)
        });
        if !foreign {
            // Nothing compared in any window: only a window too long is refused.
            let (j, e) =
                (self.entries.iter().enumerate()).find(|(j, e)| too_old(e, rev + *j as u64))?;
            let tx = Tx {
                seen_rev: Some(e.proposed_rev),
                ..e.tx(rev, Vec::new())
            };
            return Some((j, too_old_error(&tx, rev + j as u64)));
        }
        // The txs before each one join the log as its own records, and leave it after.
        let n = self.seen.log.len();
        let found = self.judge_queue(committed, rev, m, &stamp);
        self.seen.log.truncate(n);
        self.seen.inverses.truncate(n);
        found
    }

    /// [`Self::first_refused`] over the queue (not in flight, some window has another author's
    /// record): each tx made at the head with the txs before it applied, and judged.
    fn judge_queue(
        &mut self,
        committed: &Project,
        rev: u64,
        m: Option<&dyn TextMeasurer>,
        stamp: &str,
    ) -> Option<(usize, CoreError)> {
        let Pending { entries, seen, .. } = self;
        let from = seen.from;
        let mut state = committed.clone();
        let mut names: BTreeMap<String, String> = BTreeMap::new();
        for (j, e) in entries.iter().enumerate() {
            let head = rev + j as u64;
            // A held queue draws nothing.
            let mut ops = e.current.clone()?;
            for (ph, id) in &names {
                replace(&mut ops, ph, id);
            }
            let mut tx = e.tx(rev, strip_ops(&ops));
            tx.author = stamp.to_string();
            tx.seen_rev = Some(e.proposed_rev);
            if too_old(e, head) {
                return Some((j, too_old_error(&tx, head)));
            }
            let applied = apply_in(&state, &tx, ApplyEnv::measuring(m)).ok()?;
            if e.proposed_rev >= from
                && let Some(error) = judge_one(seen, &tx, &applied, &state)
            {
                return Some((j, with_seen(error, &tx, head)));
            }
            names.extend(
                applied
                    .bindings
                    .iter()
                    .map(|(k, v)| (ns(e.ord, k), v.clone())),
            );
            seen.log.push(CommittedTx {
                rev: head + 1,
                tx,
                diff: applied.diff,
                bindings: applied.bindings,
                link: None,
                // A stand-in for the judgment, never served: no reader floor (#637).
                min_schema_version: None,
            });
            seen.inverses.push(applied.inverse);
            state = applied.project;
        }
        None
    }
}

/// The store's judgment of `tx` (made at `base`, the head with the earlier pending txs applied,
/// which end `seen.log`; `applied` its apply there) over its window: the refusal, if any.
fn judge_one(seen: &Seen, tx: &Tx, applied: &Applied, base: &Project) -> Option<CoreError> {
    let seen_rev = tx.seen_rev?;
    let start = seen.log.partition_point(|c| c.rev <= seen_rev);
    let inverses: Vec<&[Op]> = seen.inverses[start..].iter().map(Vec::as_slice).collect();
    let w = Window {
        base,
        before: &seen.log[start..],
        after: &[],
        mode: Some(ApplyMode::Client),
        own_copies: &[],
    };
    match judge_rewinding(tx, &applied.diff, &w, base, &inverses) {
        Ok(Some(c)) => Some(c.into()),
        Err(e) if e.code == "CONFLICT" => Some(e),
        // Judged clean, or not judgeable here: the server decides.
        _ => None,
    }
}
